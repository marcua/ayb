use crate::error::AybError;
use crate::hosted_db::engine::DbEngine;
use crate::hosted_db::{sql_string_literal, QueryMode, QueryResult};
use rusqlite;
use rusqlite::config::DbConfig;
use rusqlite::fallible_iterator::FallibleIterator;
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use std::ops::Range;
use std::path::Path;

pub struct SqliteEngine;

impl DbEngine for SqliteEngine {
    fn query(
        &self,
        path: &Path,
        query: &str,
        query_mode: QueryMode,
    ) -> Result<QueryResult, AybError> {
        query_sqlite(path, query, false, query_mode)
    }

    fn create_snapshot(&self, db_path: &Path, snapshot_path: &Path) -> Result<(), AybError> {
        // The snapshot path embeds user-controlled entity and database
        // slugs, so it is rendered as an escaped SQL string literal
        // rather than interpolated raw. (Single quotes, not the double
        // quotes SQLite would read as an identifier.)
        let backup_query = format!("VACUUM INTO {}", sql_string_literal(snapshot_path));
        let result = query_sqlite(db_path, &backup_query, true, QueryMode::ReadOnly)?;
        if !result.rows.is_empty() {
            return Err(AybError::SnapshotError {
                message: format!("Unexpected snapshot result: {result:?}"),
            });
        }
        let result = query_sqlite(
            snapshot_path,
            "PRAGMA integrity_check;",
            false,
            QueryMode::ReadOnly,
        )?;
        if result.fields.len() != 1
            || result.rows.len() != 1
            || result.rows[0][0] != Some("ok".to_string())
        {
            return Err(AybError::SnapshotError {
                message: format!("Snapshot failed integrity check: {result:?}"),
            });
        }
        Ok(())
    }

    // VACUUM INTO writes the source database's schema cookie plus one
    // (bytes 40-43 of the header), so snapshotting a restored snapshot
    // produces a file that differs from that snapshot only there. (One
    // range is intended, not a mistyped list of byte offsets.)
    #[allow(clippy::single_range_in_vec_init)]
    fn snapshot_hash_ignored_bytes(&self) -> &'static [Range<usize>] {
        &[40..44]
    }
}

/// `allow_unsafe` disables features that prevent abuse but also
/// prevent backups/snapshots. The only known use case in the codebase
/// is for snapshots.
fn query_sqlite(
    path: &Path,
    query: &str,
    allow_unsafe: bool,
    query_mode: QueryMode,
) -> Result<QueryResult, AybError> {
    // The flags below are the default `open` flags in `rusqlite`
    // except for `..READ_ONLY` and `..READ_WRITE`.
    let mut open_flags =
        rusqlite::OpenFlags::SQLITE_OPEN_URI | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    open_flags |= match query_mode {
        QueryMode::ReadOnly => rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        QueryMode::ReadWrite => {
            rusqlite::OpenFlags::SQLITE_OPEN_CREATE | rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
        }
    };
    let conn = rusqlite::Connection::open_with_flags(path, open_flags)?;

    // Set busy timeout to 5 seconds to handle concurrent access
    conn.pragma_update(None, "busy_timeout", 5000)?;

    // Configure SQLite for optimal ayb usage
    if matches!(query_mode, QueryMode::ReadWrite) {
        // Enable WAL (Write-Ahead Logging) mode for better concurrency and performance.
        // This operation is idempotent and will convert non-WAL DBs to WAL ones.
        let _mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;

        // Set synchronous mode to FULL for maximum durability
        conn.pragma_update(None, "synchronous", "FULL")?;

        // Enable foreign key constraints
        conn.pragma_update(None, "foreign_keys", true)?;
    }

    if !allow_unsafe {
        // Disable the usage of ATTACH
        // https://www.sqlite.org/lang_attach.html
        conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
        // Prevent queries from deliberately corrupting the database
        // https://www.sqlite.org/c3ref/c_dbconfig_defensive.html
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    }

    let mut statements = rusqlite::Batch::new(&conn, query);
    let mut prepared = statements.next()?.ok_or_else(|| AybError::Other {
        message: "The query is empty".to_string(),
    })?;
    // An error here also means there is a second statement: it can fail
    // to prepare because it depends on the first, which hasn't run yet.
    if !matches!(statements.next(), Ok(None)) {
        return Err(AybError::Other {
            message: "SQLite queries can only contain one statement. Nothing was run; send each statement as its own query.".to_string(),
        });
    }
    let num_columns = prepared.column_count();
    let mut fields: Vec<String> = Vec::new();
    for column_index in 0..num_columns {
        fields.push(String::from(prepared.column_name(column_index)?))
    }

    let mut rows = prepared.query([])?;
    let mut results: Vec<Vec<Option<String>>> = Vec::new();
    while let Some(row) = rows.next().map_err(|err| match err {
        rusqlite::Error::SqliteFailure(ref code, _)
            if code.code == rusqlite::ErrorCode::ReadOnly && code.extended_code == 8 =>
        {
            AybError::NoWriteAccessError {
                message: "Attempted to write to database while in read-only mode".to_string(),
            }
        }
        _ => AybError::from(err),
    })? {
        let mut result: Vec<Option<String>> = Vec::new();
        for column_index in 0..num_columns {
            let column_value = row.get_ref(column_index)?;
            result.push(match column_value {
                ValueRef::Null => None,
                ValueRef::Integer(i) => Some(i.to_string()),
                ValueRef::Real(f) => Some(f.to_string()),
                ValueRef::Text(_t) => Some(column_value.as_str()?.to_string()),
                ValueRef::Blob(_b) => {
                    Some(std::str::from_utf8(column_value.as_bytes()?)?.to_string())
                }
            });
        }
        results.push(result);
    }
    Ok(QueryResult {
        fields,
        rows: results,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_defensive_mode_blocks_shadow_table_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlite");
        let query = |sql: &str| query_sqlite(&path, sql, false, QueryMode::ReadWrite);

        query("CREATE VIRTUAL TABLE docs USING fts5(body);").unwrap();
        query("INSERT INTO docs VALUES ('hello world');").unwrap();

        // `docs_data` is a shadow table holding the index's internals.
        // Writing to it directly can corrupt the index.
        let err = query("DELETE FROM docs_data;").unwrap_err();
        assert!(
            format!("{err:?}").contains("table docs_data may not be modified"),
            "unexpected error: {err:?}"
        );

        let result = query("SELECT body FROM docs WHERE docs MATCH 'hello';").unwrap();
        assert_eq!(result.rows, vec![vec![Some("hello world".to_string())]]);
    }

    #[test]
    fn test_only_one_statement_per_query() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlite");
        let query = |sql: &str| query_sqlite(&path, sql, false, QueryMode::ReadWrite);

        for sql in [
            "SELECT 1; SELECT 2",
            "CREATE TABLE t(a); INSERT INTO t VALUES (1);",
        ] {
            let err = query(sql).unwrap_err();
            assert!(
                err.to_string().contains("only contain one statement"),
                "unexpected error for {sql:?}: {err:?}"
            );
        }
        let result = query("SELECT name FROM sqlite_master;").unwrap();
        assert!(result.rows.is_empty(), "nothing should have run");

        for sql in ["SELECT 1;", "SELECT 1;;", "SELECT 1; -- note", "SELECT ';'"] {
            assert_eq!(query(sql).unwrap().rows.len(), 1, "failed for {sql:?}");
        }

        let err = query("-- note").unwrap_err();
        assert_eq!(err.to_string(), "The query is empty");
    }
}
