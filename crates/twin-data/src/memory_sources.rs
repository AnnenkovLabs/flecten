//! The saved memory, instruction and taste stores of each selected agent.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fl_base::paths::resolve_state_root;
use fl_base::{Abort, Result};
use fl_proto_services::twin::TwinSourceId;
use serde::Deserialize;

use crate::files::{file_name, has_extension, matching_files, regular_text};
use crate::memory_databases;
use crate::sources::{SourceMessage, program_dir};
use crate::taste::{collect_command_code_taste, memory_message, split_markdown};

#[derive(Deserialize)]
struct OwnMemory {
    records: Vec<OwnRecord>,
}

#[derive(Deserialize)]
struct OwnRecord {
    id: String,
    kind: Option<String>,
    summary: String,
    content: String,
}

fn own_memory(cwd: &Path, secrets: &[String]) -> Vec<SourceMessage> {
    let path = resolve_state_root(cwd).join("memory.json");
    let Some(memory) =
        regular_text(&path).and_then(|text| fl_base::json::from_str::<OwnMemory>(&text).ok())
    else {
        return Vec::new();
    };
    let path = path.to_string_lossy();
    memory
        .records
        .into_iter()
        .filter_map(|record| {
            let kind = record.kind.as_deref().unwrap_or("context");
            memory_message(
                TwinSourceId::Flecten,
                &format!("memory:{}", record.id),
                format!("{path}#{}", record.id),
                &format!(
                    "[Flecten Memory / {kind}] {}\n{}",
                    record.summary, record.content
                ),
                secrets,
            )
        })
        .collect()
}

struct Markdown<'a> {
    source: TwinSourceId,
    secrets: &'a [String],
    abort: &'a Abort,
    found: Vec<SourceMessage>,
}

impl Markdown<'_> {
    fn under(&self, root: PathBuf, extensions: &[&str], depth: usize) -> Result<Vec<PathBuf>> {
        let wanted = |path: &Path| has_extension(path, extensions);
        matching_files(&root, self.abort, &wanted, depth)
    }

    fn add(&mut self, files: Vec<PathBuf>, label: &dyn Fn(&Path) -> String) {
        let mut seen = HashSet::new();
        for file in files {
            if !seen.insert(file.clone()) {
                continue;
            }
            if let Some(text) = regular_text(&file) {
                self.found.extend(split_markdown(
                    &text,
                    self.source,
                    &file.to_string_lossy(),
                    &label(&file),
                    self.secrets,
                ));
            }
        }
    }
}

/// The stored memory of one agent; unreadable stores are passed over.
pub fn collect_harness_memories(
    source: TwinSourceId,
    cwd: &Path,
    home: &Path,
    secrets: &[String],
    abort: &Abort,
) -> Result<Vec<SourceMessage>> {
    use TwinSourceId::*;
    abort.check()?;
    let mut md = Markdown {
        source,
        secrets,
        abort,
        found: Vec::new(),
    };
    let fixed = |label: &'static str| move |_: &Path| label.to_owned();
    match source {
        Commandcode => return Ok(collect_command_code_taste(cwd, home, secrets, abort)?.0),
        Flecten => return Ok(own_memory(cwd, secrets)),
        Opencode => {
            let db =
                program_dir(home, "XDG_DATA_HOME", ".local/share").join("opencode/opencode.db");
            memory_databases::opencode(&db, secrets, &mut md.found);
        }
        Omp => {
            let agent = program_dir(home, "PI_CODING_AGENT_DIR", ".omp/agent");
            let banks = agent.join("memories/mnemopi/banks");
            let is_bank = |path: &Path| file_name(path) == "mnemopi.db";
            for db in matching_files(&banks, abort, &is_bank, 2)? {
                abort.check()?;
                memory_databases::mnemopi(&db, secrets, &mut md.found);
            }
            let mut files = md.under(agent.join("memories"), &["md"], 4)?;
            files.push(agent.join("AGENTS.md"));
            md.add(files, &fixed("OMP Memory"));
        }
        Codex => {
            let codex = program_dir(home, "CODEX_HOME", ".codex");
            let files = md.under(codex.join("memories"), &["md"], 2)?;
            md.add(files, &|file| format!("Codex {}", file_name(file)));
            let is_memory_db = |path: &Path| {
                let name = file_name(path).to_lowercase();
                name.starts_with("memories") && name.ends_with(".sqlite")
            };
            for db in matching_files(&codex, abort, &is_memory_db, 1)? {
                abort.check()?;
                memory_databases::codex(&db, secrets, &mut md.found);
            }
            let files = vec![codex.join("AGENTS.md"), cwd.join("AGENTS.md")];
            md.add(files, &fixed("Codex Instructions"));
        }
        Claude => {
            let in_memory = |path: &Path| {
                has_extension(path, &["md"])
                    && path.components().any(|part| part.as_os_str() == "memory")
            };
            let claude = program_dir(home, "CLAUDE_CONFIG_DIR", ".claude");
            let mut files = matching_files(&claude.join("projects"), abort, &in_memory, 4)?;
            files.extend([
                claude.join("CLAUDE.md"),
                cwd.join("CLAUDE.md"),
                cwd.join(".claude/CLAUDE.md"),
            ]);
            md.add(files, &fixed("Claude Memory"));
        }
        Hermes => {
            let hermes = program_dir(home, "HERMES_HOME", ".hermes");
            let files = md.under(hermes.join("memories"), &["md", "txt"], 3)?;
            md.add(files, &fixed("Hermes Memory"));
        }
        Kilo => {
            let mut files = md.under(home.join(".kilo/memory"), &["md"], 3)?;
            files.extend([
                home.join(".config/kilo/AGENTS.md"),
                home.join(".kilo/AGENTS.md"),
            ]);
            md.add(files, &fixed("Kilo Memory"));
        }
        Deepseek => {
            let files = md.under(home.join(".dsh/memories"), &["md"], 3)?;
            md.add(files, &fixed("DSH Memory"));
        }
        Cursor => {
            let mut files = md.under(cwd.join(".cursor/rules"), &["md", "mdc"], 3)?;
            files.push(cwd.join(".cursorrules"));
            md.add(files, &fixed("Cursor Rules"));
        }
    }
    Ok(md.found)
}
