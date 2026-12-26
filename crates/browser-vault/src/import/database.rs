//! Databases of other browsers.

use std::collections::HashMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use fl_base::{Error, Result};
use rusqlite::Connection;
use rusqlite::types::ValueRef;

/// A row by the names of its columns.
pub(super) struct Row(HashMap<String, Cell>);

enum Cell {
    Null,
    Number(f64),
    Text(String),
    Bytes(Vec<u8>),
}

impl Row {
    fn cell(&self, name: &str) -> &Cell {
        self.0.get(name).unwrap_or(&Cell::Null)
    }

    pub fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    /// Empty for a missing value.
    pub fn text(&self, name: &str) -> String {
        match self.cell(name) {
            Cell::Text(text) => text.clone(),
            Cell::Number(number) => fl_base::json::js_number(*number),
            Cell::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Cell::Null => String::new(),
        }
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        match self.cell(name) {
            Cell::Number(number) => Some(*number),
            Cell::Text(text) => text.trim().parse().ok(),
            Cell::Null | Cell::Bytes(_) => None,
        }
    }

    pub fn is_set(&self, name: &str) -> bool {
        self.number(name).is_some_and(|number| number != 0.0)
    }

    /// Empty for anything but bytes.
    pub fn bytes(&self, name: &str) -> &[u8] {
        match self.cell(name) {
            Cell::Bytes(bytes) => bytes,
            _ => &[],
        }
    }
}

/// A private folder that goes away with the copies in it.
struct Copy(PathBuf);

impl Copy {
    fn new() -> Result<Self> {
        let name = format!("fl-login-{}", fl_base::hash::uuid());
        let path = fl_base::paths::temp_dir().join(name);
        #[cfg_attr(windows, expect(unused_mut, reason = "the mode is set only on Unix"))]
        let mut folder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder
            .create(&path)
            .map_err(|error| Error::file("create", &path, error))?;
        Ok(Self(path))
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn is_held(error: &io::Error) -> bool {
    // Access denied, sharing violation, lock violation.
    let is_windows_lock = cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33));
    is_windows_lock || error.kind() == ErrorKind::ResourceBusy
}

fn failed(error: rusqlite::Error) -> Error {
    Error::invalid(format!(
        "The database of that browser cannot be read: {error}"
    ))
}

/// Reads a database from a private copy, so nothing is written into the profile and a running
/// browser is not disturbed. Nothing when the file does not exist.
pub(super) fn read_database<T>(
    path: &Path,
    read: impl FnOnce(&Connection) -> Result<T>,
) -> Result<Option<T>> {
    let folder = Copy::new()?;
    let copy = folder.0.join("db");
    // Newer rows are only in the `-wal` file while the browser runs. Its index `-shm` is made anew.
    for suffix in ["", "-wal"] {
        let with = |path: &Path| {
            let mut path = path.as_os_str().to_owned();
            path.push(suffix);
            PathBuf::from(path)
        };
        match fs::copy(with(path), with(&copy)) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound && suffix.is_empty() => {
                return Ok(None);
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) if is_held(&error) => {
                return Err(Error::invalid(
                    "That browser is holding its files. Close it and try again.",
                ));
            }
            Err(error) => return Err(Error::file("read", path, error)),
        }
    }
    let database = Connection::open(&copy).map_err(failed)?;
    read(&database).map(Some)
}

/// All rows of a table, after checking it still has the columns this reader needs.
pub(super) fn table_rows(
    database: &Connection,
    table: &str,
    required: &[&str],
) -> Result<Vec<Row>> {
    let mut query = match database.prepare(&format!("SELECT * FROM {table}")) {
        Ok(query) => query,
        Err(rusqlite::Error::SqliteFailure(error, _)) if error.extended_code.get() == 1 => {
            return Err(unknown_form());
        }
        Err(error) => return Err(failed(error)),
    };
    let names: Vec<String> = query.column_names().map(str::to_owned).collect();
    if required
        .iter()
        .any(|column| !names.iter().any(|name| name == column))
    {
        return Err(unknown_form());
    }
    let rows = query.query_map([], |row| {
        let cells = names.iter().enumerate().map(|(at, name)| {
            let cell = match row.get_ref(at)? {
                ValueRef::Null => Cell::Null,
                ValueRef::Integer(number) => Cell::Number(number as f64),
                ValueRef::Real(number) => Cell::Number(number),
                ValueRef::Text(text) => Cell::Text(String::from_utf8_lossy(text).into_owned()),
                ValueRef::Blob(bytes) => Cell::Bytes(bytes.to_vec()),
            };
            Ok((name.clone(), cell))
        });
        cells.collect::<rusqlite::Result<_>>().map(Row)
    });
    rows.and_then(Iterator::collect).map_err(failed)
}

fn unknown_form() -> Error {
    Error::invalid("That browser stores its logins in a form Flecten cannot read yet.")
}

/// The first value of a query as text; nothing without a row or when it cannot run.
pub(super) fn first_value(database: &Connection, query: &str) -> Option<Vec<u8>> {
    let value = |row: &rusqlite::Row| match row.get_ref(0)? {
        ValueRef::Integer(number) => Ok(number.to_string().into_bytes()),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => Ok(bytes.to_vec()),
        ValueRef::Null | ValueRef::Real(_) => Ok(Vec::new()),
    };
    database.query_row(query, [], value).ok()
}

/// A whole number that a query gives, 0 otherwise.
pub(super) fn version(database: &Connection, query: &str) -> u32 {
    let value = first_value(database, query).unwrap_or_default();
    String::from_utf8(value)
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}
