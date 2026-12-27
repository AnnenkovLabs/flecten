//! The read-only viewer of SQLite databases in the project.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fl_base::paths;
use fl_base::{BoxFuture, Error, Result, utf16};
use fl_proto::file_preview::{
    BlobTag, FilesSqliteCommand, SortDirection, SqliteCell, SqliteColumn, SqliteObject,
    SqliteObjectKind, SqliteResult,
};
use rusqlite::fallible_iterator::FallibleIterator;
use rusqlite::types::ValueRef;
use rusqlite::{Batch, Connection, OpenFlags, Row, Statement, params_from_iter};
use serde_json::{Number, Value};

const MAX_OBJECTS: usize = 500;
const MAX_ROWS: f64 = 500.0;
const MAX_CELL_CHARS: usize = 4096;
const MAX_BLOB_PREVIEW_BYTES: usize = 24;
/// The window stops waiting after 15 seconds; the work must end before that.
const QUERY_TIME: Duration = Duration::from_secs(10);
/// Larger integers lose digits in the window, so they go as text.
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// Stops whatever `db` runs once `limit` is over, until the returned value is dropped.
fn stop_after(db: &Connection, limit: Duration) -> std::sync::mpsc::Sender<()> {
    use std::sync::mpsc::RecvTimeoutError::Timeout;
    let handle = db.get_interrupt_handle();
    let (done, waiting) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut wait = limit;
        // Again and again: one interrupt ends only the statement that runs right then.
        while waiting.recv_timeout(wait) == Err(Timeout) {
            handle.interrupt();
            wait = Duration::from_millis(50);
        }
    });
    done
}

fn database(error: rusqlite::Error) -> Error {
    // Without the statement and the place in it: the viewer shows the message below the statement.
    match error {
        rusqlite::Error::SqlInputError { msg, .. } => Error::invalid(msg),
        other => Error::invalid(other.to_string()),
    }
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn cell(value: ValueRef<'_>) -> SqliteCell {
    match value {
        ValueRef::Null => SqliteCell::Null,
        ValueRef::Integer(number) if number.unsigned_abs() <= MAX_SAFE_INTEGER => {
            SqliteCell::Number(number.into())
        }
        ValueRef::Integer(number) => SqliteCell::Text(number.to_string()),
        ValueRef::Real(number) => {
            // Whole values are written without a fraction.
            let whole = number.fract() == 0.0 && number.abs() <= MAX_SAFE_INTEGER as f64;
            let number = if whole {
                Some(Number::from(number as i64))
            } else {
                Number::from_f64(number)
            };
            number.map_or(SqliteCell::Null, SqliteCell::Number)
        }
        ValueRef::Text(bytes) => {
            let text = String::from_utf8_lossy(bytes);
            SqliteCell::Text(if utf16::len(&text) > MAX_CELL_CHARS {
                format!("{}...", utf16::head(&text, MAX_CELL_CHARS))
            } else {
                text.into_owned()
            })
        }
        ValueRef::Blob(bytes) => {
            let hex: Vec<String> = bytes
                .iter()
                .take(MAX_BLOB_PREVIEW_BYTES)
                .map(|byte| format!("{byte:02x}"))
                .collect();
            let more = if bytes.len() > MAX_BLOB_PREVIEW_BYTES {
                " ..."
            } else {
                ""
            };
            SqliteCell::Blob {
                kind: BlobTag::Blob,
                bytes: bytes.len() as u64,
                preview: format!("{}{more}", hex.join(" ")),
            }
        }
    }
}

fn cells(row: &Row<'_>, count: usize) -> rusqlite::Result<Vec<SqliteCell>> {
    (0..count).map(|at| row.get_ref(at).map(cell)).collect()
}

fn column_names(statement: &Statement<'_>) -> Vec<String> {
    statement.column_names().map(str::to_owned).collect()
}

fn count(db: &Connection, sql: &str, params: &[String]) -> Result<u64> {
    db.query_row(sql, params_from_iter(params), |row| row.get::<_, i64>(0))
        .map(|total| total.max(0) as u64)
        .map_err(database)
}

fn pragma<T: rusqlite::types::FromSql>(db: &Connection, name: &str) -> Result<T> {
    db.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
        .map_err(database)
}

fn inspect(db: &Connection, path: String, size: u64) -> Result<SqliteResult> {
    let sql = "SELECT name, type, sql FROM sqlite_master \
               WHERE type IN ('table', 'view', 'index', 'trigger') AND name NOT LIKE 'sqlite_%' \
               ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'view' THEN 1 WHEN 'index' THEN 2 ELSE 3 END, \
               name ASC LIMIT ?";
    let mut statement = db.prepare(sql).map_err(database)?;
    let found = statement
        .query_map([MAX_OBJECTS as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(database)?;
    let objects = found
        .into_iter()
        .map(|(name, kind, sql)| {
            let kind = match kind.as_str() {
                "view" => SqliteObjectKind::View,
                "index" => SqliteObjectKind::Index,
                "trigger" => SqliteObjectKind::Trigger,
                _ => SqliteObjectKind::Table,
            };
            // A broken view or virtual table is listed without a count.
            let row_count = matches!(kind, SqliteObjectKind::Table | SqliteObjectKind::View)
                .then(|| count(db, &format!("SELECT COUNT(*) FROM {}", quote(&name)), &[]).ok())
                .flatten();
            SqliteObject {
                name,
                kind,
                sql,
                row_count,
            }
        })
        .collect();
    let encoding: String = pragma(db, "encoding")?;
    Ok(SqliteResult::Inspect {
        path,
        size: size as f64,
        page_size: pragma::<i64>(db, "page_size")?.max(0) as u64,
        page_count: pragma::<i64>(db, "page_count")?.max(0) as u64,
        encoding: if encoding.is_empty() {
            "UTF-8".into()
        } else {
            encoding
        },
        objects,
    })
}

struct TableRead {
    table: String,
    limit: u64,
    offset: u64,
    order_by: Option<String>,
    order_dir: Option<SortDirection>,
    search: Option<String>,
}

fn read_table(db: &Connection, path: String, read: TableRead) -> Result<SqliteResult> {
    let exists =
        "SELECT name FROM sqlite_master WHERE type IN ('table', 'view') AND name = ? LIMIT 1";
    let table: String = db
        .query_row(exists, [&read.table], |row| row.get(0))
        .map_err(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => {
                Error::invalid(format!("table or view not found: {}", read.table))
            }
            error => database(error),
        })?;
    let quoted = quote(&table);
    let mut statement = db
        .prepare(&format!("PRAGMA table_info({quoted})"))
        .map_err(database)?;
    let columns = statement
        .query_map([], |row| {
            Ok(SqliteColumn {
                name: row.get("name")?,
                kind: row.get::<_, Option<String>>("type")?.unwrap_or_default(),
                notnull: row.get::<_, i64>("notnull")? != 0,
                pk: row.get::<_, i64>("pk")? != 0,
            })
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(database)?;

    let search = read.search.as_deref().map(fl_base::strings::trim);
    let mut filter = String::new();
    let mut params = Vec::new();
    if let Some(search) = search.filter(|search| !search.is_empty() && !columns.is_empty()) {
        let escaped = search
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let predicates: Vec<String> = columns
            .iter()
            .map(|column| {
                let name = quote(&column.name);
                format!("CAST({name} AS TEXT) LIKE ? ESCAPE '\\'")
            })
            .collect();
        filter = format!(" WHERE {}", predicates.join(" OR "));
        params = vec![format!("%{escaped}%"); columns.len()];
    }
    let mut order = String::new();
    if let Some(wanted) = &read.order_by {
        if !columns.iter().any(|column| column.name == *wanted) {
            return Err(Error::invalid(format!("unknown column: {wanted}")));
        }
        let direction = match read.order_dir {
            Some(SortDirection::Desc) => "DESC",
            _ => "ASC",
        };
        order = format!(" ORDER BY {} {direction}", quote(wanted));
    }
    let total_rows = count(
        db,
        &format!("SELECT COUNT(*) FROM {quoted}{filter}"),
        &params,
    )?;
    let sql = format!(
        "SELECT * FROM {quoted}{filter}{order} LIMIT {} OFFSET {}",
        read.limit, read.offset
    );
    let mut statement = db.prepare(&sql).map_err(database)?;
    let width = statement.column_count();
    let rows = statement
        .query_map(params_from_iter(&params), |row| cells(row, width))
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(database)?;
    Ok(SqliteResult::Table {
        path,
        table,
        columns,
        rows,
        total_rows,
        offset: read.offset,
        limit: read.limit,
    })
}

fn query(db: &Connection, path: String, sql: &str, limit: usize) -> Result<SqliteResult> {
    let sql = fl_base::strings::trim(sql);
    let empty = || Error::invalid("SQL query cannot be empty.");
    if sql.is_empty() {
        return Err(empty());
    }
    let started = Instant::now();
    // Only the first statement runs.
    let mut statement = Batch::new(db, sql)
        .next()
        .map_err(database)?
        .ok_or_else(empty)?;
    let columns = column_names(&statement);
    let width = columns.len();
    let mut rows = Vec::new();
    let mut truncated = false;
    let mut found = statement.query([]).map_err(database)?;
    while let Some(row) = found.next().map_err(database)? {
        if rows.len() >= limit {
            truncated = true;
            break;
        }
        rows.push(cells(row, width).map_err(database)?);
    }
    let duration_ms = (started.elapsed().as_secs_f64() * 10_000.0).round() / 10.0;
    Ok(SqliteResult::Query {
        path,
        columns,
        rows,
        truncated,
        duration_ms,
    })
}

/// A whole number from `low` to `high`, `fallback` when absent.
fn whole(value: Option<f64>, fallback: u64, low: f64, high: f64, name: &str) -> Result<u64> {
    match value {
        None => Ok(fallback),
        Some(value) if value.fract() == 0.0 && value >= low && value <= high => Ok(value as u64),
        Some(_) => Err(Error::invalid(format!("Invalid {name}"))),
    }
}

fn named(value: &str, name: &str, max: usize, min: usize) -> Result<()> {
    let length = utf16::len(value);
    if length < min || length > max {
        return Err(Error::invalid(format!("Invalid {name}")));
    }
    Ok(())
}

fn run(cwd: &Path, command: FilesSqliteCommand) -> Result<SqliteResult> {
    let (FilesSqliteCommand::Inspect { path }
    | FilesSqliteCommand::Table { path, .. }
    | FilesSqliteCommand::Query { path, .. }) = &command;
    crate::check_path(path)?;
    let (root, target) = crate::resolve_in_project(cwd, path)?;
    let info = std::fs::metadata(&target).map_err(|error| Error::file("read", &target, error))?;
    if !info.is_file() {
        return Err(Error::invalid(format!("not a regular file: {path}")));
    }
    let shown = paths::relative_posix(&root, &target).unwrap_or_default();
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(&target, flags)
        .map_err(|error| Error::invalid(format!("Could not open SQLite database: {error}")))?;
    db.busy_timeout(Duration::from_secs(1)).map_err(database)?;
    let _limit = stop_after(&db, QUERY_TIME);
    match command {
        FilesSqliteCommand::Inspect { .. } => inspect(&db, shown, info.len()),
        FilesSqliteCommand::Table {
            table,
            limit,
            offset,
            order_by,
            order_dir,
            search,
            ..
        } => {
            named(&table, "table", 256, 1)?;
            if let Some(order_by) = &order_by {
                named(order_by, "orderBy", 256, 1)?;
            }
            if let Some(search) = &search {
                named(search, "search", 256, 0)?;
            }
            let read = TableRead {
                table,
                limit: whole(limit, 100, 1.0, MAX_ROWS, "limit")?,
                offset: whole(offset, 0, 0.0, MAX_SAFE_INTEGER as f64, "offset")?,
                order_by,
                order_dir,
                search,
            };
            read_table(&db, shown, read)
        }
        FilesSqliteCommand::Query { sql, limit, .. } => {
            named(&sql, "sql", 20_000, 1)?;
            let limit = whole(limit, 200, 1.0, MAX_ROWS, "limit")?;
            query(&db, shown, &sql, limit as usize)
        }
    }
}

/// Runs `{action: "inspect" | "table" | "query", path, ..}` on a database opened read-only.
pub fn inspect_sqlite_file(cwd: PathBuf, input: Value) -> BoxFuture<'static, Result<SqliteResult>> {
    crate::on_disk(move || run(&cwd, crate::command(input, "database command")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_statement_without_an_end_is_stopped() {
        let db = Connection::open_in_memory().unwrap();
        let _limit = stop_after(&db, Duration::from_millis(50));
        let endless =
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n) SELECT count(*) FROM n";
        for _ in 0..2 {
            assert!(count(&db, endless, &[]).is_err());
        }
    }
}
