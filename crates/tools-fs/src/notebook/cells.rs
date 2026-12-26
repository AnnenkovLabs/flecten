//! One cell of a notebook changed, the rest kept as it was written.

use fl_base::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json, ser};

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    Replace,
    Insert,
    Delete,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Replace => "replace",
            Self::Insert => "insert",
            Self::Delete => "delete",
        }
    }
}

/// What to change, as the arguments of `notebook_edit` say it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookEdit {
    pub(super) path: String,
    #[serde(default)]
    cell_id: Option<String>,
    #[serde(default)]
    cell_number: Option<usize>,
    mode: Mode,
    #[serde(default)]
    cell_type: Option<String>,
    #[serde(default)]
    source: Option<String>,
}

/// The new text of the notebook and what happened to it.
pub struct NotebookChange {
    pub text: String,
    pub summary: String,
}

/// Jupyter stores a cell as its lines, each keeping its newline.
fn as_lines(source: &str) -> Value {
    source.split_inclusive('\n').collect::<Vec<_>>().into()
}

fn joined(source: &Value) -> String {
    match source {
        Value::Array(lines) => lines.iter().filter_map(Value::as_str).collect(),
        other => other.as_str().unwrap_or_default().to_owned(),
    }
}

fn kind_of(cell: &Value) -> &str {
    cell["cell_type"].as_str().unwrap_or_default()
}

/// Code cells carry outputs and others may not, whatever the cell was before.
fn shape(cell: &mut Map<String, Value>) {
    if cell.get("cell_type").and_then(Value::as_str) == Some("code") {
        cell.insert("outputs".into(), json!([]));
        cell.insert("execution_count".into(), Value::Null);
        cell.shift_remove("attachments");
    } else {
        cell.shift_remove("outputs");
        cell.shift_remove("execution_count");
    }
}

fn named(cell: &Value, index: usize) -> String {
    let id = cell["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map_or_else(String::new, |id| format!(", id {id}"));
    format!("cell {} ({}{id})", index + 1, kind_of(cell))
}

fn valid_cell(cell: &Value) -> bool {
    let source = &cell["source"];
    cell["cell_type"].is_string()
        && (source.is_string()
            || source
                .as_array()
                .is_some_and(|lines| lines.iter().all(Value::is_string)))
        && cell.get("id").is_none_or(Value::is_string)
}

/// Where the cell is: `None` when none is named, `Some(None)` for before the first.
fn find(cells: &[Value], edit: &NotebookEdit) -> Result<Option<Option<usize>>> {
    if let Some(id) = &edit.cell_id {
        let index = cells.iter().position(|cell| cell["id"] == id.as_str());
        return index.map(|index| Some(Some(index))).ok_or_else(|| {
            Error::invalid(format!("No cell has id {id}. Read the notebook again."))
        });
    }
    let Some(number) = edit.cell_number else {
        return Ok(None);
    };
    if number == 0 && edit.mode == Mode::Insert {
        return Ok(Some(None));
    }
    if number < 1 || number > cells.len() {
        return Err(Error::invalid(format!(
            "There is no cell {number}: the notebook has {}.",
            cells.len()
        )));
    }
    Ok(Some(Some(number - 1)))
}

fn apply(cells: &mut Vec<Value>, has_ids: bool, edit: &NotebookEdit) -> Result<String> {
    let index = find(cells, edit)?;
    let source = |verb: &str| {
        edit.source
            .as_deref()
            .ok_or_else(|| Error::invalid(format!("{verb} needs source.")))
    };
    if edit.mode == Mode::Insert {
        let source = source("insert")?;
        let at = match index {
            None => cells.len(),
            Some(before) => before.map_or(0, |index| index + 1),
        };
        let mut cell = Map::new();
        cell.insert(
            "cell_type".into(),
            edit.cell_type.as_deref().unwrap_or("code").into(),
        );
        if has_ids {
            let id = loop {
                let id = fl_base::hash::uuid()[..8].to_owned();
                if !cells.iter().any(|cell| cell["id"] == id.as_str()) {
                    break id;
                }
            };
            cell.insert("id".into(), id.into());
        }
        cell.insert("metadata".into(), json!({}));
        cell.insert("source".into(), as_lines(source));
        shape(&mut cell);
        let cell = Value::Object(cell);
        let summary = format!("Inserted {}.", named(&cell, at));
        cells.insert(at, cell);
        return Ok(summary);
    }
    let Some(index) = index.flatten() else {
        return Err(Error::invalid(format!(
            "{} needs cellId or cellNumber, as read shows them.",
            edit.mode.name()
        )));
    };
    if edit.mode == Mode::Delete {
        let cell = cells.remove(index);
        return Ok(format!("Deleted {}.", named(&cell, index)));
    }
    let source = source("replace")?;
    let cell = &mut cells[index];
    let kind = edit
        .cell_type
        .clone()
        .unwrap_or_else(|| kind_of(cell).to_owned());
    if joined(&cell["source"]) == source && kind == kind_of(cell) {
        return Err(Error::invalid("The edit leaves the cell unchanged."));
    }
    let ran = cell["outputs"]
        .as_array()
        .is_some_and(|out| !out.is_empty());
    cell["source"] = if cell["source"].is_string() {
        source.into()
    } else {
        as_lines(source)
    };
    cell["cell_type"] = kind.into();
    if let Some(map) = cell.as_object_mut() {
        shape(map);
    }
    let cleared = if ran {
        " Its old outputs are cleared."
    } else {
        ""
    };
    Ok(format!("Replaced {}.{cleared}", named(cell, index)))
}

/// The indent of the second line, which is that of one level.
fn indent_of(raw: &str) -> &str {
    let Some((_, rest)) = raw.split_once('\n') else {
        return "";
    };
    let end = rest.len() - rest.trim_start().len();
    let indent = &rest[..end];
    &indent[..indent.find(['\r', '\n']).unwrap_or(indent.len())]
}

/// The notebook text with one cell changed; metadata, key order and layout stay as they were.
pub fn change_notebook(raw: &str, edit: &NotebookEdit) -> Result<NotebookChange> {
    if edit.cell_id.is_some() && edit.cell_number.is_some() {
        return Err(Error::invalid("Give cellId or cellNumber, not both."));
    }
    let body = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut notebook: Value = serde_json::from_str(body)
        .map_err(|error| Error::invalid(format!("The notebook is not valid JSON: {error}")))?;
    let refused = || Error::invalid("This is not a Jupyter notebook of format 4 or later.");
    let format = notebook["nbformat"]
        .as_i64()
        .filter(|&n| n >= 4)
        .ok_or_else(refused)?;
    let has_ids = format > 4 || notebook["nbformat_minor"].as_i64().unwrap_or(0) >= 5;
    let cells = notebook
        .get_mut("cells")
        .and_then(Value::as_array_mut)
        .filter(|cells| cells.iter().all(valid_cell))
        .ok_or_else(refused)?;
    let summary = apply(cells, has_ids, edit)?;
    let indent = indent_of(body);
    let bytes = if indent.is_empty() {
        serde_json::to_vec(&notebook)
    } else {
        let mut bytes = Vec::new();
        let formatter = ser::PrettyFormatter::with_indent(indent.as_bytes());
        notebook
            .serialize(&mut ser::Serializer::with_formatter(&mut bytes, formatter))
            .map(|()| bytes)
    };
    let bytes = bytes.map_err(|error| Error::invalid(error.to_string()))?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if body.ends_with('\n') {
        text.push('\n');
    }
    if body.contains("\r\n") {
        text = text.replace('\n', "\r\n");
    }
    if body.len() < raw.len() {
        text.insert(0, '\u{feff}');
    }
    Ok(NotebookChange { text, summary })
}
