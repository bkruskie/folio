use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::{Result, StorageError};

/// One numbered schema change. Versions must start at 1 and increase by exactly 1.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub version: u32,
    pub name: &'static str,
    pub sql: &'static str,
}

impl Migration {
    fn checksum(&self) -> String {
        hex::encode(Sha256::digest(self.sql.as_bytes()))
    }
}

/// A migrated SQLite database.
pub struct Database {
    conn: Connection,
    path: PathBuf,
}

impl Database {
    /// Open (creating if needed) and migrate. Before applying migrations to a database that
    /// already has a schema, a consistent snapshot is written to `backup_dir`.
    pub fn open(path: &Path, migrations: &[Migration], backup_dir: &Path) -> Result<Self> {
        validate_list(migrations)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path)?;
        configure(&conn)?;
        migrate(&mut conn, path, migrations, backup_dir)?;
        Ok(Self {
            conn,
            path: path.to_path_buf(),
        })
    }

    /// In-memory database for tests.
    pub fn open_in_memory(migrations: &[Migration]) -> Result<Self> {
        validate_list(migrations)?;
        let mut conn = Connection::open_in_memory()?;
        harden(&conn)?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        apply(&mut conn, migrations, 0, None)?;
        Ok(Self {
            conn,
            path: PathBuf::from(":memory:"),
        })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn schema_version(&self) -> Result<u32> {
        current_version(&self.conn)
    }

    /// Consistent online backup to `dest` (SQLite backup API; safe while in use).
    pub fn backup_to(&self, dest: &Path) -> Result<()> {
        backup(&self.conn, dest)
    }
}

/// An extra connection to a database that [`Database::open`] has already created and migrated
/// (worker threads use their own connections; WAL lets them read while another writes).
/// Refuses a database whose schema version differs from `expected_version`.
pub fn connect(path: &Path, expected_version: u32) -> Result<Connection> {
    let conn = Connection::open(path)?;
    configure(&conn)?;
    let v: u32 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if v != expected_version {
        return Err(StorageError::InvalidMigrations(format!(
            "database is at version {v}, expected {expected_version}"
        )));
    }
    Ok(conn)
}

/// Defences for a database that may have come from somewhere else (a `.folio` package, a
/// hand-off, a project folder copied in): audit 2026-12, O9. `SQLITE_DBCONFIG_DEFENSIVE` refuses
/// what only a corrupting tool needs (`writable_schema`, writes to shadow tables, turning the
/// journal off); `TRUSTED_SCHEMA` off keeps triggers and views from calling functions with side
/// effects; `cell_size_check` makes SQLite check every page's cells as it reads them, so a
/// crafted page is reported as damage instead of being parsed further. Folio's own databases
/// need none of what these refuse, so every connection gets them.
pub fn harden(conn: &Connection) -> Result<()> {
    use rusqlite::config::DbConfig;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_WRITABLE_SCHEMA, false)?;
    conn.pragma_update(None, "cell_size_check", true)?;
    Ok(())
}

fn configure(conn: &Connection) -> Result<()> {
    harden(conn)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

fn validate_list(m: &[Migration]) -> Result<()> {
    for (i, mig) in m.iter().enumerate() {
        if mig.version as usize != i + 1 {
            return Err(StorageError::InvalidMigrations(format!(
                "expected version {} at position {}, found {}",
                i + 1,
                i,
                mig.version
            )));
        }
    }
    Ok(())
}

const META: &str = "CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY, name TEXT NOT NULL, checksum TEXT NOT NULL, applied_at INTEGER NOT NULL)";

fn current_version(conn: &Connection) -> Result<u32> {
    conn.execute_batch(META)?;
    let v: Option<u32> = conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))?;
    Ok(v.unwrap_or(0))
}

fn migrate(conn: &mut Connection, path: &Path, migrations: &[Migration], backup_dir: &Path) -> Result<()> {
    let current = current_version(conn)?;
    let known = migrations.len() as u32;
    if current > known {
        return Err(StorageError::NewerSchema {
            found: current,
            known,
        });
    }
    // Detect drift: an already-applied migration whose SQL has since changed.
    for m in &migrations[..current as usize] {
        let stored: Option<String> = conn
            .query_row(
                "SELECT checksum FROM schema_migrations WHERE version = ?1",
                [m.version],
                |r| r.get(0),
            )
            .optional()?;
        if stored.as_deref() != Some(m.checksum().as_str()) {
            return Err(StorageError::MigrationDrift { version: m.version });
        }
    }
    if current == known {
        return Ok(());
    }
    let backup_path = if current > 0 {
        std::fs::create_dir_all(backup_dir)?;
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("db");
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let dest = backup_dir.join(format!("{stem}-v{current}-{ts}.sqlite"));
        backup(conn, &dest)?;
        Some(dest)
    } else {
        None
    };
    apply(conn, migrations, current, backup_path)
}

/// Apply every migration after `from` in a single transaction: all or nothing.
///
/// Foreign keys are off while migrations run (SQLite's documented way to rebuild a table that
/// others reference: with them on, dropping the old table would cascade or be refused), and every
/// reference is checked before commit: a migration that leaves one dangling is rolled back.
fn apply(conn: &mut Connection, migrations: &[Migration], from: u32, backup: Option<PathBuf>) -> Result<()> {
    conn.execute_batch(META)?;
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let res = apply_all(conn, migrations, from, backup);
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    res
}

fn apply_all(
    conn: &mut Connection,
    migrations: &[Migration],
    from: u32,
    backup: Option<PathBuf>,
) -> Result<()> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for m in &migrations[from as usize..] {
        let res = tx.execute_batch(m.sql).and_then(|_| {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            tx.execute(
                "INSERT INTO schema_migrations (version, name, checksum, applied_at) VALUES (?1, ?2, ?3, ?4)",
                params![m.version, m.name, m.checksum(), now],
            )
            .map(|_| ())
        });
        if let Err(e) = res {
            // Dropping `tx` rolls back every migration in this run.
            return Err(StorageError::MigrationFailed {
                version: m.version,
                message: e.to_string(),
                backup,
            });
        }
    }
    let dangling: Option<String> = tx
        .query_row(
            "SELECT \"table\" || ' -> ' || parent FROM pragma_foreign_key_check LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(d) = dangling {
        return Err(StorageError::MigrationFailed {
            version: migrations.last().map_or(0, |m| m.version),
            message: format!("a reference would be left dangling ({d})"),
            backup,
        });
    }
    tx.commit()?;
    Ok(())
}

fn backup(conn: &Connection, dest: &Path) -> Result<()> {
    let mut out = Connection::open(dest)?;
    let b = rusqlite::backup::Backup::new(conn, &mut out)?;
    b.run_to_completion(256, std::time::Duration::from_millis(0), None)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1: Migration = Migration {
        version: 1,
        name: "notes",
        sql: "CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL);",
    };
    const V2: Migration = Migration {
        version: 2,
        name: "notes_tag",
        sql: "ALTER TABLE notes ADD COLUMN tag TEXT;",
    };
    const V2_BAD: Migration = Migration {
        version: 2,
        name: "broken",
        sql: "ALTER TABLE does_not_exist ADD COLUMN x TEXT;",
    };

    const P1: Migration = Migration {
        version: 1,
        name: "parent and child",
        sql: "CREATE TABLE parent (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
              CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER NOT NULL REFERENCES parent(id));
              CREATE TRIGGER parent_kept BEFORE DELETE ON parent BEGIN SELECT RAISE(ABORT, 'kept'); END;",
    };
    /// Rebuild a referenced table (relax a NOT NULL) the way SQLite documents it.
    const P2_REBUILD: Migration = Migration {
        version: 2,
        name: "rebuild parent",
        sql: "CREATE TABLE parent_new (id INTEGER PRIMARY KEY, name TEXT);
              INSERT INTO parent_new SELECT id, name FROM parent;
              DROP TABLE parent;
              ALTER TABLE parent_new RENAME TO parent;
              CREATE TRIGGER parent_kept BEFORE DELETE ON parent BEGIN SELECT RAISE(ABORT, 'kept'); END;",
    };
    /// A rebuild that loses a row something still points at.
    const P2_DANGLING: Migration = Migration {
        version: 2,
        name: "rebuild parent badly",
        sql: "CREATE TABLE parent_new (id INTEGER PRIMARY KEY, name TEXT);
              DROP TABLE parent;
              ALTER TABLE parent_new RENAME TO parent;",
    };

    fn with_child(db: &Path, bk: &Path) {
        let d = Database::open(db, &[P1], bk).expect("v1");
        d.conn()
            .execute("INSERT INTO parent VALUES (1, 'a')", [])
            .expect("p");
        d.conn()
            .execute("INSERT INTO child VALUES (1, 1)", [])
            .expect("c");
    }

    #[test]
    fn a_referenced_table_can_be_rebuilt_and_references_stay_enforced() {
        let (_d, db, bk) = dirs();
        with_child(&db, &bk);
        let d = Database::open(&db, &[P1, P2_REBUILD], &bk).expect("rebuild");
        d.conn()
            .execute("INSERT INTO parent VALUES (2, NULL)", [])
            .expect("relaxed");
        // Foreign keys are on again after migrating.
        assert!(d.conn().execute("INSERT INTO child VALUES (2, 99)", []).is_err());
        assert!(d.conn().execute("DELETE FROM parent WHERE id = 1", []).is_err());
    }

    #[test]
    fn a_migration_that_leaves_a_reference_dangling_is_rolled_back() {
        let (_d, db, bk) = dirs();
        with_child(&db, &bk);
        let e = Database::open(&db, &[P1, P2_DANGLING], &bk)
            .map(|_| ())
            .expect_err("dangling");
        assert!(e.to_string().contains("dangling"), "{e}");
        let d = Database::open(&db, &[P1], &bk).expect("still v1");
        assert_eq!(d.schema_version().expect("v"), 1);
        let n: i64 = d
            .conn()
            .query_row("SELECT COUNT(*) FROM parent", [], |r| r.get(0))
            .expect("n");
        assert_eq!(n, 1, "the old table and its row are intact");
    }

    fn dirs() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().expect("tempdir");
        let db = d.path().join("project.sqlite");
        let bk = d.path().join("backups");
        (d, db, bk)
    }

    #[test]
    fn fresh_database_migrates_without_backup() {
        let (_d, db, bk) = dirs();
        let database = Database::open(&db, &[V1, V2], &bk).expect("open");
        assert_eq!(database.schema_version().expect("version"), 2);
        assert!(!bk.exists(), "no backup for a brand-new database");
        let mode: String = database
            .conn()
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .expect("pragma");
        assert_eq!(mode.to_lowercase(), "wal");
    }

    #[test]
    fn upgrade_takes_backup_first_and_keeps_data() {
        let (_d, db, bk) = dirs();
        {
            let d1 = Database::open(&db, &[V1], &bk).expect("v1");
            d1.conn()
                .execute("INSERT INTO notes (body) VALUES ('kept')", [])
                .expect("insert");
        }
        let d2 = Database::open(&db, &[V1, V2], &bk).expect("v2");
        assert_eq!(d2.schema_version().expect("v"), 2);
        let body: String = d2
            .conn()
            .query_row("SELECT body FROM notes", [], |r| r.get(0))
            .expect("row");
        assert_eq!(body, "kept");
        let backups: Vec<_> = std::fs::read_dir(&bk).expect("bk dir").collect();
        assert_eq!(backups.len(), 1);
        let path = backups[0].as_ref().expect("entry").path();
        let old = Connection::open(&path).expect("open backup");
        let v: u32 = old
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
            .expect("v");
        assert_eq!(v, 1, "backup holds the pre-upgrade schema");
    }

    #[test]
    fn failed_migration_leaves_previous_version_and_data_intact() {
        let (_d, db, bk) = dirs();
        {
            let d1 = Database::open(&db, &[V1], &bk).expect("v1");
            d1.conn()
                .execute("INSERT INTO notes (body) VALUES ('safe')", [])
                .expect("insert");
        }
        let err = Database::open(&db, &[V1, V2_BAD], &bk).err().expect("must fail");
        match err {
            StorageError::MigrationFailed { version, backup, .. } => {
                assert_eq!(version, 2);
                assert!(backup.expect("backup path recorded").exists());
            }
            other => panic!("unexpected error {other}"),
        }
        let d1 = Database::open(&db, &[V1], &bk).expect("reopen at v1");
        assert_eq!(d1.schema_version().expect("v"), 1);
        let body: String = d1
            .conn()
            .query_row("SELECT body FROM notes", [], |r| r.get(0))
            .expect("row");
        assert_eq!(body, "safe");
    }

    #[test]
    fn multi_step_upgrade_is_all_or_nothing() {
        let (_d, db, bk) = dirs();
        Database::open(&db, &[V1], &bk).expect("v1");
        let v3_bad = Migration {
            version: 3,
            name: "bad",
            sql: "SELECT * FROM nope;",
        };
        assert!(Database::open(&db, &[V1, V2, v3_bad], &bk).is_err());
        let d = Database::open(&db, &[V1], &bk).expect("still v1");
        assert_eq!(d.schema_version().expect("v"), 1, "v2 must not be half-applied");
    }

    #[test]
    fn detects_drift_and_newer_schema() {
        let (_d, db, bk) = dirs();
        Database::open(&db, &[V1, V2], &bk).expect("v2");
        let changed = Migration {
            version: 1,
            name: "notes",
            sql: "CREATE TABLE notes (id INTEGER PRIMARY KEY);",
        };
        assert!(matches!(
            Database::open(&db, &[changed, V2], &bk),
            Err(StorageError::MigrationDrift { version: 1 })
        ));
        assert!(matches!(
            Database::open(&db, &[V1], &bk),
            Err(StorageError::NewerSchema { found: 2, known: 1 })
        ));
    }

    #[test]
    fn rejects_gapped_migration_lists() {
        let (_d, db, bk) = dirs();
        let v3 = Migration {
            version: 3,
            name: "x",
            sql: "",
        };
        assert!(matches!(
            Database::open(&db, &[V1, v3], &bk),
            Err(StorageError::InvalidMigrations(_))
        ));
    }

    /// Audit O9: every connection is defensive, distrusts its schema's functions and checks
    /// cells; a database edited to make its schema writable cannot be.
    #[test]
    fn every_connection_is_defensive() {
        use rusqlite::config::DbConfig;
        let (_d, db, bk) = dirs();
        let database = Database::open(&db, &[V1], &bk).expect("open");
        for c in [database.conn(), &connect(&db, 1).expect("connect")] {
            assert!(c
                .db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE)
                .expect("defensive"));
            assert!(!c
                .db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA)
                .expect("trusted"));
            let check: bool = c
                .query_row("PRAGMA cell_size_check", [], |r| r.get(0))
                .expect("pragma");
            assert!(check);
            // Defensive mode ignores writable_schema, so sqlite_schema cannot be edited directly.
            c.execute_batch("PRAGMA writable_schema = ON;")
                .expect("accepted, but ignored");
            assert!(c
                .execute(
                    "UPDATE sqlite_schema SET sql = 'CREATE TABLE notes (x)' WHERE name = 'notes'",
                    []
                )
                .is_err());
        }
        let mem = Database::open_in_memory(&[V1]).expect("memory");
        assert!(mem
            .conn()
            .db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE)
            .expect("defensive"));
    }
}
