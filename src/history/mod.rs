use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

const DATABASE_FILE: &str = "history.sqlite3";

pub mod runtime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SnapshotId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Package,
    ManagedTool,
}

impl EntryKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Package => "package",
            Self::ManagedTool => "managed_tool",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "package" => Ok(Self::Package),
            "managed_tool" => Ok(Self::ManagedTool),
            _ => bail!("unknown snapshot entry kind {value:?}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotEntry {
    pub kind: EntryKind,
    pub name: String,
    pub version: String,
    pub manager: String,
    pub source: String,
    pub architecture: Option<String>,
    pub install_reason: Option<String>,
    pub explicit: Option<bool>,
    pub dependencies_available: bool,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationStatus {
    Pending,
    Succeeded,
    Failed,
}

impl OperationStatus {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "pending" => Ok(Self::Pending),
            "succeeded" => Ok(Self::Succeeded),
            "failed" => Ok(Self::Failed),
            _ => bail!("unknown snapshot operation status {value:?}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotOperation {
    pub name: String,
    pub target: Option<String>,
    pub status: OperationStatus,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: SnapshotId,
    pub captured_at: String,
    pub operation: SnapshotOperation,
    pub entries: Vec<SnapshotEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotSummary {
    pub id: SnapshotId,
    pub captured_at: String,
    pub operation: SnapshotOperation,
    pub entry_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct HistoryFilter {
    pub query: Option<String>,
    pub package: Option<String>,
    pub source: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotDiff {
    pub older: SnapshotId,
    pub newer: SnapshotId,
    pub added: Vec<SnapshotEntry>,
    pub removed: Vec<SnapshotEntry>,
    pub changed: Vec<EntryChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryChange {
    pub before: SnapshotEntry,
    pub after: SnapshotEntry,
}

#[derive(Debug)]
pub struct SnapshotStore {
    connection: Connection,
    path: PathBuf,
}

impl SnapshotStore {
    pub fn open(data_dir: &Path) -> Result<Self> {
        let directory = data_dir.join("db");
        match fs::symlink_metadata(&directory) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                bail!(
                    "history database directory must be a real directory: {}",
                    directory.display()
                )
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir_all(&directory).with_context(|| {
                    format!("create history database directory {}", directory.display())
                })?;
                let metadata = fs::symlink_metadata(&directory).with_context(|| {
                    format!("inspect history database directory {}", directory.display())
                })?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    bail!(
                        "history database directory must be a real directory: {}",
                        directory.display()
                    );
                }
            }
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("inspect history database directory {}", directory.display())
                });
            }
        }
        crate::core::config::set_private_dir(&directory).with_context(|| {
            format!(
                "restrict history database directory {}",
                directory.display()
            )
        })?;

        let path = directory.join(DATABASE_FILE);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                bail!(
                    "history database must not be a symbolic link: {}",
                    path.display()
                )
            }
            Ok(metadata) if !metadata.is_file() => {
                bail!(
                    "history database path is not a regular file: {}",
                    path.display()
                )
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                create_private_database_file(&path)?;
            }
            Err(error) => {
                return Err(error).with_context(|| format!("inspect {}", path.display()));
            }
        }
        crate::core::config::set_private_file(&path)
            .with_context(|| format!("restrict history database file {}", path.display()))?;

        let connection = Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
                | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .with_context(|| format!("open package history database {}", path.display()))?;
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .context("enable package history foreign keys")?;
        connection
            .pragma_update(None, "journal_mode", "DELETE")
            .context("select package history rollback journal")?;
        connection
            .pragma_update(None, "synchronous", "FULL")
            .context("set package history durability")?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS snapshots (
                    id INTEGER PRIMARY KEY,
                    captured_at TEXT NOT NULL,
                    operation_name TEXT NOT NULL,
                    operation_target TEXT,
                    operation_status TEXT NOT NULL CHECK (operation_status IN ('pending', 'succeeded', 'failed')),
                    operation_summary TEXT
                );
                CREATE TABLE IF NOT EXISTS snapshot_entries (
                    snapshot_id INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
                    kind TEXT NOT NULL CHECK (kind IN ('package', 'managed_tool')),
                    name TEXT NOT NULL,
                    version TEXT NOT NULL,
                    manager TEXT NOT NULL,
                    source TEXT NOT NULL,
                    architecture TEXT,
                    install_reason TEXT,
                    explicit INTEGER CHECK (explicit IN (0, 1)),
                    dependencies_available INTEGER NOT NULL CHECK (dependencies_available IN (0, 1)),
                    PRIMARY KEY (snapshot_id, kind, manager, name)
                );
                CREATE TABLE IF NOT EXISTS snapshot_dependencies (
                    snapshot_id INTEGER NOT NULL,
                    entry_kind TEXT NOT NULL,
                    entry_manager TEXT NOT NULL,
                    entry_name TEXT NOT NULL,
                    dependency_name TEXT NOT NULL,
                    PRIMARY KEY (snapshot_id, entry_kind, entry_manager, entry_name, dependency_name),
                    FOREIGN KEY (snapshot_id, entry_kind, entry_manager, entry_name)
                        REFERENCES snapshot_entries(snapshot_id, kind, manager, name)
                        ON DELETE CASCADE
                );
                CREATE INDEX IF NOT EXISTS snapshots_captured_at_idx
                    ON snapshots(captured_at DESC, id DESC);
                CREATE INDEX IF NOT EXISTS snapshot_entries_name_idx
                    ON snapshot_entries(name COLLATE NOCASE);
                CREATE INDEX IF NOT EXISTS snapshot_entries_source_idx
                    ON snapshot_entries(manager COLLATE NOCASE, source COLLATE NOCASE);",
            )
            .context("create package history tables")?;

        Ok(Self { connection, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn capture(
        &mut self,
        captured_at: &str,
        operation: &SnapshotOperation,
        entries: &[SnapshotEntry],
    ) -> Result<SnapshotId> {
        let captured_at = captured_at
            .parse::<jiff::Timestamp>()
            .context("snapshot timestamp must be a valid RFC 3339 timestamp")?
            .to_string();
        validate_required("operation name", &operation.name)?;
        validate_entries(entries)?;

        let transaction = self
            .connection
            .transaction()
            .context("begin package snapshot transaction")?;
        transaction
            .execute(
                "INSERT INTO snapshots
                    (captured_at, operation_name, operation_target, operation_status, operation_summary)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    captured_at,
                    operation.name,
                    operation.target,
                    operation.status.as_str(),
                    operation.summary,
                ],
            )
            .context("insert package snapshot")?;
        let id = SnapshotId(transaction.last_insert_rowid());
        for entry in entries {
            transaction
                .execute(
                    "INSERT INTO snapshot_entries
                        (snapshot_id, kind, name, version, manager, source, architecture,
                         install_reason, explicit, dependencies_available)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        id.0,
                        entry.kind.as_str(),
                        entry.name,
                        entry.version,
                        entry.manager,
                        entry.source,
                        entry.architecture,
                        entry.install_reason,
                        entry
                            .explicit
                            .map(|explicit| if explicit { 1_i64 } else { 0_i64 }),
                        entry.dependencies_available,
                    ],
                )
                .with_context(|| format!("insert snapshot entry {:?}", entry.name))?;
            for dependency in entry.dependencies.iter().collect::<BTreeSet<_>>() {
                transaction
                    .execute(
                        "INSERT INTO snapshot_dependencies
                            (snapshot_id, entry_kind, entry_manager, entry_name, dependency_name)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            id.0,
                            entry.kind.as_str(),
                            entry.manager,
                            entry.name,
                            dependency
                        ],
                    )
                    .with_context(|| {
                        format!("insert dependency {dependency:?} for {:?}", entry.name)
                    })?;
            }
        }
        transaction
            .commit()
            .context("commit package snapshot transaction")?;
        Ok(id)
    }

    pub fn complete_operation(
        &mut self,
        id: SnapshotId,
        status: OperationStatus,
        summary: Option<&str>,
    ) -> Result<()> {
        if status == OperationStatus::Pending {
            bail!("a completed operation must be succeeded or failed");
        }
        let changed = self
            .connection
            .execute(
                "UPDATE snapshots
                 SET operation_status = ?2, operation_summary = ?3
                 WHERE id = ?1 AND operation_status = 'pending'",
                params![id.0, status.as_str(), summary],
            )
            .with_context(|| format!("complete package operation for snapshot {}", id.0))?;
        if changed == 0 {
            let exists = self
                .connection
                .query_row("SELECT 1 FROM snapshots WHERE id = ?1", [id.0], |_| Ok(()))
                .optional()
                .context("check package snapshot existence")?
                .is_some();
            if !exists {
                bail!("package snapshot {} does not exist", id.0);
            }
            bail!("package snapshot {} operation is already complete", id.0);
        }
        Ok(())
    }

    pub fn list(&self, filter: &HistoryFilter) -> Result<Vec<SnapshotSummary>> {
        let since = filter
            .since
            .as_deref()
            .map(|value| history_time_bound(value, false))
            .transpose()?;
        let until = filter
            .until
            .as_deref()
            .map(|value| history_time_bound(value, true))
            .transpose()?;
        let mut statement = self.connection.prepare(
            "SELECT s.id, s.captured_at, s.operation_name, s.operation_target,
                    s.operation_status, s.operation_summary,
                    (SELECT COUNT(*) FROM snapshot_entries e WHERE e.snapshot_id = s.id)
             FROM snapshots s
             WHERE (?1 IS NULL OR s.captured_at >= ?1)
               AND (?2 IS NULL OR s.captured_at <= ?2)
               AND (?3 IS NULL OR EXISTS (
                    SELECT 1 FROM snapshot_entries e
                    WHERE e.snapshot_id = s.id AND e.name = ?3 COLLATE NOCASE
               ))
               AND (?4 IS NULL OR EXISTS (
                    SELECT 1 FROM snapshot_entries e
                    WHERE e.snapshot_id = s.id
                      AND (e.manager = ?4 COLLATE NOCASE OR e.source = ?4 COLLATE NOCASE)
               ))
               AND (?5 IS NULL OR
                    instr(lower(s.operation_name || ' ' || COALESCE(s.operation_target, '') || ' ' || COALESCE(s.operation_summary, '')), lower(?5)) > 0
                    OR EXISTS (
                        SELECT 1 FROM snapshot_entries e
                        WHERE e.snapshot_id = s.id
                          AND instr(lower(e.name || ' ' || e.version || ' ' || e.manager || ' ' || e.source), lower(?5)) > 0
                    )
               )
             ORDER BY s.captured_at DESC, s.id DESC",
        )?;
        let rows = statement.query_map(
            params![
                since.as_deref(),
                until.as_deref(),
                filter.package.as_deref(),
                filter.source.as_deref(),
                filter.query.as_deref(),
            ],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            },
        )?;
        rows.map(|row| {
            let (id, captured_at, name, target, status, summary, count) = row?;
            Ok(SnapshotSummary {
                id: SnapshotId(id),
                captured_at,
                operation: SnapshotOperation {
                    name,
                    target,
                    status: OperationStatus::parse(&status)?,
                    summary,
                },
                entry_count: usize::try_from(count).context("snapshot entry count is negative")?,
            })
        })
        .collect()
    }

    pub fn get(&self, id: SnapshotId) -> Result<Option<Snapshot>> {
        let header = self
            .connection
            .query_row(
                "SELECT captured_at, operation_name, operation_target,
                        operation_status, operation_summary
                 FROM snapshots WHERE id = ?1",
                [id.0],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<String>>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((captured_at, name, target, status, summary)) = header else {
            return Ok(None);
        };
        let mut entries = self.read_entries(id)?;
        entries.sort_by(|left, right| {
            (left.kind.as_str(), &left.manager, &left.name).cmp(&(
                right.kind.as_str(),
                &right.manager,
                &right.name,
            ))
        });
        Ok(Some(Snapshot {
            id,
            captured_at,
            operation: SnapshotOperation {
                name,
                target,
                status: OperationStatus::parse(&status)?,
                summary,
            },
            entries,
        }))
    }

    pub fn compare(&self, older: SnapshotId, newer: SnapshotId) -> Result<SnapshotDiff> {
        let older_snapshot = self
            .get(older)?
            .with_context(|| format!("older package snapshot {} does not exist", older.0))?;
        let newer_snapshot = self
            .get(newer)?
            .with_context(|| format!("newer package snapshot {} does not exist", newer.0))?;
        let old = keyed_entries(older_snapshot.entries);
        let new = keyed_entries(newer_snapshot.entries);
        let mut added = Vec::new();
        let mut removed = Vec::new();
        let mut changed = Vec::new();
        for (key, old_entry) in &old {
            match new.get(key) {
                None => removed.push(old_entry.clone()),
                Some(new_entry) if new_entry != old_entry => changed.push(EntryChange {
                    before: old_entry.clone(),
                    after: new_entry.clone(),
                }),
                Some(_) => {}
            }
        }
        for (key, new_entry) in new {
            if !old.contains_key(&key) {
                added.push(new_entry);
            }
        }
        Ok(SnapshotDiff {
            older,
            newer,
            added,
            removed,
            changed,
        })
    }

    pub fn find_by_timestamp(&self, timestamp: &str) -> Result<Vec<SnapshotSummary>> {
        let prefix = compact_timestamp_prefix(timestamp)?;
        let mut statement = self.connection.prepare(
            "SELECT s.id, s.captured_at, s.operation_name, s.operation_target,
                    s.operation_status, s.operation_summary,
                    (SELECT COUNT(*) FROM snapshot_entries e WHERE e.snapshot_id = s.id)
             FROM snapshots s WHERE substr(s.captured_at, 1, length(?1)) = ?1
             ORDER BY s.captured_at DESC, s.id DESC",
        )?;
        let rows = statement.query_map([prefix], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, i64>(6)?,
            ))
        })?;
        rows.map(|row| {
            let (id, captured_at, name, target, status, summary, count) = row?;
            Ok(SnapshotSummary {
                id: SnapshotId(id),
                captured_at,
                operation: SnapshotOperation {
                    name,
                    target,
                    status: OperationStatus::parse(&status)?,
                    summary,
                },
                entry_count: usize::try_from(count).context("snapshot entry count is negative")?,
            })
        })
        .collect()
    }

    fn read_entries(&self, id: SnapshotId) -> Result<Vec<SnapshotEntry>> {
        let mut statement = self.connection.prepare(
            "SELECT kind, name, version, manager, source, architecture,
                    install_reason, explicit, dependencies_available
             FROM snapshot_entries WHERE snapshot_id = ?1
             ORDER BY kind, manager COLLATE NOCASE, name COLLATE NOCASE",
        )?;
        let rows = statement.query_map([id.0], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<bool>>(7)?,
                row.get::<_, bool>(8)?,
            ))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let (
                kind,
                name,
                version,
                manager,
                source,
                architecture,
                install_reason,
                explicit,
                dependencies_available,
            ) = row?;
            let mut dependencies = self.read_dependencies(id, &kind, &manager, &name)?;
            dependencies.sort_unstable();
            entries.push(SnapshotEntry {
                kind: EntryKind::parse(&kind)?,
                name,
                version,
                manager,
                source,
                architecture,
                install_reason,
                explicit,
                dependencies_available,
                dependencies,
            });
        }
        Ok(entries)
    }

    fn read_dependencies(
        &self,
        id: SnapshotId,
        kind: &str,
        manager: &str,
        name: &str,
    ) -> Result<Vec<String>> {
        let mut statement = self.connection.prepare(
            "SELECT dependency_name FROM snapshot_dependencies
             WHERE snapshot_id = ?1 AND entry_kind = ?2 AND entry_manager = ?3 AND entry_name = ?4
             ORDER BY dependency_name COLLATE NOCASE",
        )?;
        let rows = statement.query_map(params![id.0, kind, manager, name], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("read package snapshot dependencies")
    }
}

fn validate_required(label: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() {
        bail!("{label} must not be empty");
    }
    if value.contains('\0') {
        bail!("{label} must not contain a NUL character");
    }
    Ok(())
}

fn validate_entries(entries: &[SnapshotEntry]) -> Result<()> {
    let mut identities = BTreeSet::new();
    for entry in entries {
        validate_required("snapshot entry name", &entry.name)?;
        validate_required("snapshot entry version", &entry.version)?;
        validate_required("snapshot entry manager", &entry.manager)?;
        validate_required("snapshot entry source", &entry.source)?;
        if !identities.insert((
            entry.kind.as_str(),
            entry.manager.to_ascii_lowercase(),
            entry.name.to_ascii_lowercase(),
        )) {
            bail!(
                "snapshot contains duplicate {} {:?} from {:?}",
                entry.kind.as_str(),
                entry.name,
                entry.manager
            );
        }
        if entry.dependencies_available {
            for dependency in &entry.dependencies {
                validate_required("dependency name", dependency)?;
            }
        } else if !entry.dependencies.is_empty() {
            bail!("snapshot dependencies are present but marked unavailable");
        }
    }
    Ok(())
}

fn keyed_entries(entries: Vec<SnapshotEntry>) -> BTreeMap<(String, String, String), SnapshotEntry> {
    entries
        .into_iter()
        .map(|entry| {
            (
                (
                    entry.kind.as_str().to_owned(),
                    entry.manager.to_ascii_lowercase(),
                    entry.name.to_ascii_lowercase(),
                ),
                entry,
            )
        })
        .collect()
}

fn compact_timestamp_prefix(timestamp: &str) -> Result<String> {
    if timestamp.len() == 12 && timestamp.bytes().all(|byte| byte.is_ascii_digit()) {
        let prefix = format!(
            "{}-{}-{}T{}:{}",
            &timestamp[0..4],
            &timestamp[4..6],
            &timestamp[6..8],
            &timestamp[8..10],
            &timestamp[10..12]
        );
        format!("{prefix}:00Z")
            .parse::<jiff::Timestamp>()
            .context("snapshot timestamp is not a valid calendar time")?;
        return Ok(prefix);
    }
    if timestamp.len() == 20
        && timestamp.as_bytes().get(4) == Some(&b'-')
        && timestamp.as_bytes().get(7) == Some(&b'-')
        && timestamp.as_bytes().get(10) == Some(&b'T')
        && timestamp.ends_with('Z')
    {
        return Ok(timestamp.to_owned());
    }
    bail!("snapshot timestamp must be YYYYMMDDHHMM or an RFC 3339 UTC timestamp")
}

fn history_time_bound(timestamp: &str, upper: bool) -> Result<String> {
    if timestamp.len() == 12 && timestamp.bytes().all(|byte| byte.is_ascii_digit()) {
        let prefix = compact_timestamp_prefix(timestamp)?;
        return Ok(if upper {
            format!("{prefix}:59.999999999Z")
        } else {
            format!("{prefix}:00Z")
        });
    }
    let parsed = timestamp
        .parse::<jiff::Timestamp>()
        .context("history time filter must be a valid RFC 3339 timestamp")?;
    Ok(parsed.to_string())
}

fn create_private_database_file(path: &Path) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(path) {
        Ok(file) => {
            drop(file);
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let metadata = fs::symlink_metadata(path)
                .with_context(|| format!("inspect concurrently created {}", path.display()))?;
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                bail!(
                    "history database path is not a regular file: {}",
                    path.display()
                );
            }
            Ok(())
        }
        Err(error) => {
            Err(error).with_context(|| format!("create history database file {}", path.display()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EntryKind, HistoryFilter, OperationStatus, SnapshotEntry, SnapshotOperation, SnapshotStore,
    };
    use std::fs;
    use tempfile::tempdir;

    fn entry(name: &str, version: &str) -> SnapshotEntry {
        SnapshotEntry {
            kind: EntryKind::Package,
            name: name.to_owned(),
            version: version.to_owned(),
            manager: "apt".to_owned(),
            source: "system".to_owned(),
            architecture: Some("amd64".to_owned()),
            install_reason: Some("user".to_owned()),
            explicit: Some(true),
            dependencies_available: true,
            dependencies: vec!["libc6".to_owned()],
        }
    }

    fn operation() -> SnapshotOperation {
        SnapshotOperation {
            name: "install".to_owned(),
            target: Some("editor".to_owned()),
            status: OperationStatus::Pending,
            summary: None,
        }
    }

    #[test]
    fn creates_private_database_under_data_db_and_round_trips_snapshot() {
        let temp = tempdir().expect("temporary directory");
        let mut store = SnapshotStore::open(temp.path()).expect("open snapshot store");
        let id = store
            .capture(
                "2026-12-31T12:00:00Z",
                &operation(),
                &[entry("editor", "1.0")],
            )
            .expect("capture snapshot");
        let snapshot = store
            .get(id)
            .expect("read snapshot")
            .expect("snapshot exists");
        assert_eq!(snapshot.entries, vec![entry("editor", "1.0")]);
        assert_eq!(snapshot.operation.status, OperationStatus::Pending);
        assert_eq!(store.path(), temp.path().join("db").join("history.sqlite3"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let directory = fs::metadata(temp.path().join("db")).expect("db directory");
            let database = fs::metadata(store.path()).expect("database file");
            assert_eq!(directory.permissions().mode() & 0o777, 0o700);
            assert_eq!(database.permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn snapshot_capture_is_atomic_and_duplicate_entries_are_rejected() {
        let temp = tempdir().expect("temporary directory");
        let mut store = SnapshotStore::open(temp.path()).expect("open snapshot store");
        let error = store
            .capture(
                "2026-12-31T12:00:00Z",
                &operation(),
                &[entry("editor", "1.0"), entry("editor", "2.0")],
            )
            .expect_err("duplicate identity must be rejected");
        assert!(error.to_string().contains("duplicate"));
        assert!(
            store
                .list(&HistoryFilter::default())
                .expect("list snapshots")
                .is_empty()
        );
    }

    #[test]
    fn lists_filters_compares_and_completes_operations() {
        let temp = tempdir().expect("temporary directory");
        let mut store = SnapshotStore::open(temp.path()).expect("open snapshot store");
        let old = store
            .capture(
                "2026-12-31T12:00:00Z",
                &operation(),
                &[entry("editor", "1.0")],
            )
            .expect("capture old snapshot");
        store
            .complete_operation(old, OperationStatus::Succeeded, Some("installed"))
            .expect("complete old operation");
        let new = store
            .capture(
                "2026-12-31T12:05:00Z",
                &operation(),
                &[entry("editor", "2.0"), entry("shell", "3.0")],
            )
            .expect("capture new snapshot");
        let filtered = store
            .list(&HistoryFilter {
                package: Some("shell".to_owned()),
                ..HistoryFilter::default()
            })
            .expect("filter snapshots");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, new);
        let diff = store.compare(old, new).expect("compare snapshots");
        assert_eq!(
            diff.added
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>(),
            ["shell"]
        );
        assert_eq!(diff.changed.len(), 1);
        assert_eq!(diff.changed[0].before.version, "1.0");
        assert_eq!(diff.changed[0].after.version, "2.0");
        let timestamp = store
            .find_by_timestamp("202612311205")
            .expect("find timestamp");
        assert_eq!(timestamp.len(), 1);
        assert_eq!(timestamp[0].id, new);
    }

    #[test]
    fn rejects_database_symlinks_without_following_them() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let temp = tempdir().expect("temporary directory");
            let data = temp.path().join("data");
            let database_dir = data.join("db");
            fs::create_dir_all(&database_dir).expect("create database directory");
            let outside = temp.path().join("outside.sqlite3");
            fs::write(&outside, b"not a database").expect("create outside file");
            symlink(&outside, database_dir.join("history.sqlite3")).expect("create symlink");
            let error = SnapshotStore::open(&data).expect_err("reject database symlink");
            assert!(error.to_string().contains("symbolic link"));
            assert_eq!(
                fs::read(outside).expect("read outside file"),
                b"not a database"
            );
        }
    }
}
