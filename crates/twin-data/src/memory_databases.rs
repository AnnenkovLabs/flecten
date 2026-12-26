//! Memory that other agents keep in SQLite. A busy or unknown store gives nothing.

use std::path::Path;

use fl_proto_services::twin::TwinSourceId;
use rusqlite::{Connection, OpenFlags, Row};

use crate::sources::SourceMessage;
use crate::taste::memory_message;

struct Bank<'a> {
    db: Connection,
    path: String,
    secrets: &'a [String],
    found: &'a mut Vec<SourceMessage>,
}

/// What one row becomes: session, reference after `#` and text.
type Item = (String, String, String);

impl Bank<'_> {
    /// Reads every row of a table that exists; one bad row drops the table.
    fn table(
        &mut self,
        source: TwinSourceId,
        table: &str,
        sql: &str,
        item: &dyn Fn(&Row<'_>) -> rusqlite::Result<Option<Item>>,
    ) -> rusqlite::Result<()> {
        let exists = self
            .db
            .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1")?
            .exists([table])?;
        if !exists {
            return Ok(());
        }
        let mut statement = self.db.prepare(sql)?;
        let items = statement
            .query_map([], |row| item(row))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (session, reference, text) in items.into_iter().flatten() {
            self.found.extend(memory_message(
                source,
                &session,
                format!("{}#{reference}", self.path),
                &text,
                self.secrets,
            ));
        }
        Ok(())
    }
}

fn open<'a>(
    path: &Path,
    secrets: &'a [String],
    found: &'a mut Vec<SourceMessage>,
) -> rusqlite::Result<Bank<'a>> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Ok(Bank {
        db: Connection::open_with_flags(path, flags)?,
        path: path.to_string_lossy().into_owned(),
        secrets,
        found,
    })
}

fn filled(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.is_empty())
}

pub(crate) fn mnemopi(path: &Path, secrets: &[String], found: &mut Vec<SourceMessage>) {
    let mut read = || -> rusqlite::Result<()> {
        let mut bank = open(path, secrets, found)?;
        let session = format!("memory:{}", bank.path);
        let omp = TwinSourceId::Omp;
        let topical = |word: &'static str, short: &'static str| {
            let session = session.clone();
            move |row: &Row<'_>| {
                let id: i64 = row.get(0)?;
                let body: String = row.get(1)?;
                let text = match filled(row.get(2)?) {
                    Some(topic) => format!("[OMP Memory / {word}: {topic}] {body}"),
                    None => format!("[OMP Memory / {word}] {body}"),
                };
                Ok(Some((session.clone(), format!("{short}-{id}"), text)))
            }
        };
        bank.table(
            omp,
            "memoria_preferences",
            "SELECT id, preference, topic FROM memoria_preferences",
            &topical("Preference", "pref"),
        )?;
        bank.table(
            omp,
            "memoria_instructions",
            "SELECT id, instruction, topic FROM memoria_instructions WHERE active = 1",
            &topical("Instruction", "instr"),
        )?;
        bank.table(
            omp,
            "memoria_facts",
            "SELECT id, fact_type, key, value FROM memoria_facts",
            &|row| {
                let id: i64 = row.get(0)?;
                let label: Vec<String> = [filled(row.get(1)?), filled(row.get(2)?)]
                    .into_iter()
                    .flatten()
                    .collect();
                let value: String = row.get(3)?;
                let text = if label.is_empty() {
                    format!("[OMP Memory] {value}")
                } else {
                    format!("[OMP Memory / {}] {value}", label.join(": "))
                };
                Ok(Some((session.clone(), format!("fact-{id}"), text)))
            },
        )?;
        bank.table(
            omp,
            "working_memory",
            "SELECT id, content, memory_type FROM working_memory WHERE superseded_by IS NULL",
            &|row| {
                let id: String = row.get(0)?;
                let content: String = row.get(1)?;
                let text = match filled(row.get(2)?).filter(|kind| kind != "unknown") {
                    Some(kind) => format!("[OMP Memory / {kind}] {content}"),
                    None => format!("[OMP Memory] {content}"),
                };
                Ok(Some((session.clone(), format!("wm-{id}"), text)))
            },
        )
    };
    // A store that cannot be read is no reason to stop the import.
    let _ = read();
}

pub(crate) fn codex(path: &Path, secrets: &[String], found: &mut Vec<SourceMessage>) {
    let mut read = || -> rusqlite::Result<()> {
        open(path, secrets, found)?.table(
            TwinSourceId::Codex,
            "stage1_outputs",
            "SELECT thread_id, raw_memory, rollout_summary FROM stage1_outputs",
            &|row| {
                let thread: String = row.get(0)?;
                let body: Vec<String> = [filled(row.get(1)?), filled(row.get(2)?)]
                    .into_iter()
                    .flatten()
                    .collect();
                Ok((!body.is_empty()).then(|| {
                    let text = format!("[Codex Memory]\n{}", body.join("\n\n"));
                    (format!("memory:{thread}"), thread, text)
                }))
            },
        )
    };
    let _ = read();
}

pub(crate) fn opencode(path: &Path, secrets: &[String], found: &mut Vec<SourceMessage>) {
    let mut read = || -> rusqlite::Result<()> {
        open(path, secrets, found)?.table(
            TwinSourceId::Opencode,
            "instruction_entry",
            "SELECT session_id, key, value FROM instruction_entry WHERE removed = 0 AND value IS NOT NULL",
            &|row| {
                let session: String = row.get(0)?;
                let key: String = row.get(1)?;
                Ok(filled(row.get(2)?).map(|value| {
                    let text = format!("[OpenCode Memory / {key}] {value}");
                    (format!("memory:{session}"), key, text)
                }))
            },
        )
    };
    let _ = read();
}
