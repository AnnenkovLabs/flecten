//! The system prompt of a line, built once and kept the same so that its cache holds.

use std::path::Path;

use fl_base::{BoxFuture, Error, Result, prompt, time, utf16};
use fl_proto_services::lines::LinesLine;

use super::memory::{Memory, PAGES, lock, render};
use super::rules::line_prompt;
use super::source::flecten_source;

fn projects(line: &LinesLine) -> String {
    let Some(projects) = &line.projects else {
        return "All projects".to_owned();
    };
    let names: Vec<_> = projects
        .iter()
        .map(|path| {
            let name = Path::new(path).file_name();
            name.map_or_else(String::new, |name| name.to_string_lossy().into_owned())
        })
        .collect();
    names.join(", ")
}

impl Memory {
    pub(super) fn description(&self) -> String {
        let line = self.book().line.clone();
        let source = match flecten_source() {
            Some(source) => {
                format!(
                    "`{}` (version {})",
                    source.display(),
                    env!("CARGO_PKG_VERSION")
                )
            }
            None => "not part of this install".to_owned(),
        };
        let others: Vec<_> = (self.lines)()
            .iter()
            .filter(|other| other.id != line.id)
            .map(|other| {
                let role = utf16::head(&other.role, 200);
                format!(
                    "- {} ({}): {}. {role}",
                    other.name,
                    other.id,
                    projects(other)
                )
            })
            .collect();
        let others = match others.is_empty() {
            true => "None.".to_owned(),
            false => others.join("\n"),
        };
        let role = match line.role.is_empty() {
            true => "Not set yet. Ask what they want you for when it matters.",
            false => &line.role,
        };
        render(
            &prompt!("lines/line.md"),
            &[
                ("id", &line.id),
                ("name", &line.name),
                ("folder", &self.folder),
                ("projects", &projects(&line)),
                ("source", &source),
                ("role", role),
                ("others", &others),
            ],
        )
    }

    /// Builds the system prompt anew at the next turn and forgets the waiting notes.
    pub fn compact(&self) {
        let mut state = lock(&self.state);
        state.frozen = None;
        state.pending.clear();
    }

    /// The system prompt, the same text until `compact`.
    pub fn prompt<'a>(&'a self, cwd: &'a Path) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let rules = line_prompt(&self.book().line);
            let fresh = {
                let state = lock(&self.state);
                state.frozen.is_none() || rules.len() != state.rules
            };
            let description = fresh.then(|| self.description());
            let (cell, described) = {
                let mut state = lock(&self.state);
                // Turning GitHub on or off is the one settings change that rewrites it at once.
                if let Some(description) = description {
                    state.described = description;
                    state.frozen = None;
                }
                state.rules = rules.len();
                let cell = state.frozen.get_or_insert_default().clone();
                (cell, state.described.clone())
            };
            let build = async {
                let mut parts = vec![prompt!("lines/system.md").trim().to_owned()];
                parts.extend(rules);
                parts.push(described);
                for (name, title) in PAGES {
                    parts.push(format!("## {title}\n\n{}", self.body(name).await?));
                }
                let now = time::now_ms();
                let day = time::local_day(now);
                let zone = time::time_zone_label(now);
                let date = render(
                    &prompt!("time/environment.md"),
                    &[("date", &day), ("zone", &zone)],
                );
                let platform = match std::env::consts::OS {
                    "macos" => "darwin",
                    "windows" => "win32",
                    other => other,
                };
                parts.push(format!(
                    "# Environment\n\nWorking directory: {}\nPlatform: {platform}\n{date}",
                    cwd.display()
                ));
                Ok::<_, Error>(parts.join("\n\n"))
            };
            cell.get_or_try_init(|| build).await.cloned()
        })
    }
}
