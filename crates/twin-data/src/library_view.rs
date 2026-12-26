//! The library as plain files that Twin can walk. These texts reach the model.

use std::collections::BTreeMap;

use fl_base::strings::{locale_compare, trim};
use fl_proto_services::twin::{TwinArea, TwinEntry, TwinLayer};

/// Letters and digits survive, everything else becomes one dash: a name that is safe on every disk.
pub fn folder_name(value: &str) -> String {
    let mut name = String::new();
    for char in value.to_lowercase().chars() {
        if char.is_alphabetic() || char.is_ascii_digit() {
            name.push(char);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    let name = name.strip_suffix('-').unwrap_or(&name);
    if name.is_empty() {
        "other".to_owned()
    } else {
        name.to_owned()
    }
}

fn one_line(text: &str) -> String {
    trim(&text.replace('\n', " ")).to_owned()
}

fn section(lines: &mut Vec<String>, title: &str, text: &str) {
    if !trim(text).is_empty() {
        lines.extend([format!("## {title}"), String::new(), text.to_owned()]);
    }
}

fn entry_file(entry: &TwinEntry) -> String {
    let case = &entry.candidate;
    let area = case.area.as_ref().map_or_else(
        || "everywhere".to_owned(),
        |area| match &area.subtype {
            Some(subtype) => format!("{} / {subtype}", area.area_type),
            None => area.area_type.clone(),
        },
    );
    let mut lines = vec![
        format!("# {}", one_line(&case.summary)),
        String::new(),
        format!("- ID: {}", case.id),
        format!("- Layer: {}", case.layer.as_str()),
        format!("- Area: {area}"),
        format!(
            "- Reaction: {}, strength {} of 3",
            case.reaction.as_str(),
            case.strength
        ),
        format!("- Situation: {}", one_line(&case.applies_when)),
    ];
    if !case.basis.is_empty() {
        lines.push(format!("- Seen in: {}", case.basis.join(", ")));
    }
    lines.push(String::new());
    section(&mut lines, "What the agent did", &case.before);
    for item in &case.evidence {
        section(&mut lines, "What I said", &item.quote);
    }
    section(&mut lines, "What it became", &case.after);
    section(&mut lines, "Notes", &case.content);
    format!("{}\n", lines.join("\n"))
}

fn line(entry: &TwinEntry) -> String {
    let case = &entry.candidate;
    format!(
        "- `{}` ({} {}) {}. Situation: {}",
        case.id,
        case.reaction.as_str(),
        case.strength,
        one_line(&case.summary),
        one_line(&case.applies_when)
    )
}

fn listing(title: &str, entries: &[&TwinEntry]) -> String {
    let mut lines = vec![format!("# {title}"), String::new()];
    for (heading, layer) in [
        ("Rules I stated myself", TwinLayer::Rule),
        ("Repeated in different sessions", TwinLayer::Pattern),
        ("Single cases", TwinLayer::Case),
        (
            "Older summaries without the work behind them",
            TwinLayer::Hint,
        ),
    ] {
        let rows: Vec<String> = entries
            .iter()
            .filter(|entry| entry.candidate.layer == layer)
            .map(|entry| line(entry))
            .collect();
        if !rows.is_empty() {
            lines.extend([format!("## {heading}"), String::new()]);
            lines.extend(rows);
            lines.push(String::new());
        }
    }
    format!("{}\n", lines.join("\n"))
}

/// Rows of the area index: what kinds of work have cases, and how many.
pub fn area_index(areas: &[&TwinArea]) -> String {
    let mut types: Vec<(&str, Vec<(&str, usize)>)> = Vec::new();
    for area in areas {
        let at = match types.iter().position(|(name, _)| *name == area.area_type) {
            Some(at) => at,
            None => {
                types.push((&area.area_type, Vec::new()));
                types.len() - 1
            }
        };
        let subtype = area.subtype.as_deref().unwrap_or_default();
        let subtypes = &mut types[at].1;
        match subtypes.iter_mut().find(|(name, _)| *name == subtype) {
            Some((_, count)) => *count += 1,
            None => subtypes.push((subtype, 1)),
        }
    }
    types.sort_by(|(a, _), (b, _)| locale_compare(a, b));
    let rows: Vec<String> = types
        .into_iter()
        .map(|(name, subtypes)| {
            let total: usize = subtypes.iter().map(|(_, count)| count).sum();
            let named: Vec<String> = subtypes
                .iter()
                .filter(|(subtype, _)| !subtype.is_empty())
                .map(|(subtype, count)| format!("{subtype} ({count})"))
                .collect();
            if named.is_empty() {
                format!("- {name} ({total})")
            } else {
                format!("- {name} ({total}): {}", named.join(", "))
            }
        })
        .collect();
    rows.join("\n")
}

/// An id from a file on disk never leaves its folder.
fn case_path(folder: &str, id: &str) -> String {
    format!("{folder}cases/{}.md", id.replace(['/', '\\', '\0'], "-"))
}

/// The whole library as plain files, keyed by path relative to its folder.
pub fn library_files(entries: &[TwinEntry]) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let areas: Vec<&TwinArea> = entries
        .iter()
        .filter_map(|entry| entry.candidate.area.as_ref())
        .collect();
    let common: Vec<&TwinEntry> = entries
        .iter()
        .filter(|entry| entry.candidate.area.is_none())
        .collect();
    files.insert(
        "index.md".to_owned(),
        format!(
            "# Library\n\nFolders are `<type>/<subtype>`. Each has an `index.md` with one line per entry; `cases/<id>.md` holds the full story. `common.md` applies everywhere.\n\n{}\n",
            area_index(&areas)
        ),
    );
    files.insert("common.md".to_owned(), listing("Everywhere", &common));
    for entry in &common {
        files.insert(case_path("", &entry.candidate.id), entry_file(entry));
    }
    let mut folders: BTreeMap<String, (String, Vec<&TwinEntry>)> = BTreeMap::new();
    for entry in entries {
        let Some(area) = &entry.candidate.area else {
            continue;
        };
        let subtype = area.subtype.as_deref().unwrap_or("general");
        let folder = format!("{}/{}", folder_name(&area.area_type), folder_name(subtype));
        folders
            .entry(folder)
            .or_insert_with(|| (format!("{} / {subtype}", area.area_type), Vec::new()))
            .1
            .push(entry);
    }
    for (folder, (title, group)) in folders {
        files.insert(format!("{folder}/index.md"), listing(&title, &group));
        for entry in group {
            let path = case_path(&format!("{folder}/"), &entry.candidate.id);
            files.insert(path, entry_file(entry));
        }
    }
    files
}
