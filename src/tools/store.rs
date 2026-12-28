use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::binary::{safe_binary_name, safe_version_component};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallScope {
    User,
    System,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ManagedTool {
    pub name: String,
    pub repository: String,
    pub version: String,
    pub scope: InstallScope,
    pub paths: Vec<PathBuf>,
    pub installed_at: String,
}

pub struct ManagedToolStore {
    path: PathBuf,
}

impl ManagedToolStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            path: data_dir.into().join("managed-tools.json"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn list(&self) -> Result<Vec<ManagedTool>> {
        Ok(self.load()?.into_values().collect())
    }

    pub fn get(&self, name: &str) -> Result<Option<ManagedTool>> {
        let name = safe_binary_name(name)?;
        Ok(self.load()?.remove(&name))
    }

    pub fn record_install(&self, tool: ManagedTool) -> Result<()> {
        validate_record(&tool)?;
        let mut records = self.load()?;
        records.insert(tool.name.clone(), tool);
        self.save(&records)
    }

    pub fn forget_after_removal(&self, name: &str, removed_paths: &[PathBuf]) -> Result<()> {
        let name = safe_binary_name(name)?;
        let mut records = self.load()?;
        let record = records.get(&name).ok_or_else(|| {
            anyhow::anyhow!(crate::common::i18n::text_with(
                "commands.tools.not_installed",
                &[("name", &name)],
            ))
        })?;
        if removed_paths.is_empty()
            || removed_paths
                .iter()
                .any(|path| !record.paths.contains(path))
        {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.tools.store.removal.confirmation.must.name.recorded.managed.paths"
                )
            );
        }
        let removed = removed_paths
            .iter()
            .collect::<std::collections::BTreeSet<_>>();
        let remaining = record
            .paths
            .iter()
            .filter(|path| !removed.contains(path))
            .cloned()
            .collect::<Vec<_>>();
        if remaining.is_empty() {
            records.remove(&name);
        } else {
            records
                .get_mut(&name)
                .ok_or_else(|| {
                    anyhow::anyhow!(crate::common::i18n::text_with(
                        "commands.tools.not_installed",
                        &[("name", &name)],
                    ))
                })?
                .paths = remaining;
        }
        self.save(&records)
    }

    fn load(&self) -> Result<BTreeMap<String, ManagedTool>> {
        if !self.path.exists() {
            return Ok(BTreeMap::new());
        }
        let raw = fs::read(&self.path).with_context(|| {
            crate::common::i18n::text_with(
                "domain.tools.store.read_records",
                &[("path", &self.path.display().to_string())],
            )
        })?;
        let records: BTreeMap<String, ManagedTool> = serde_json::from_slice(&raw).context(
            crate::common::i18n::text("domain.tools.store.parsing.managed.tool.records"),
        )?;
        for (name, record) in &records {
            validate_record(record)?;
            if name != &record.name {
                bail!(
                    "{}",
                    crate::common::i18n::text(
                        "domain.tools.store.managed.tool.record.key.does.not.match.its.tool.name"
                    )
                );
            }
        }
        Ok(records)
    }

    fn save(&self, records: &BTreeMap<String, ManagedTool>) -> Result<()> {
        let parent = self.path.parent().ok_or_else(|| {
            anyhow::anyhow!(crate::common::i18n::text(
                "commands.tools.executable_parent_missing"
            ))
        })?;
        fs::create_dir_all(parent).with_context(|| {
            crate::common::i18n::text_with(
                "domain.tools.store.create_directory",
                &[("path", &parent.display().to_string())],
            )
        })?;
        let temp_path = self
            .path
            .with_extension(format!("json.{}.tmp", std::process::id()));
        let bytes = serde_json::to_vec_pretty(records)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .with_context(|| {
                crate::common::i18n::text_with(
                    "domain.tools.store.create_record",
                    &[("path", &temp_path.display().to_string())],
                )
            })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        let result = (|| -> Result<()> {
            file.write_all(&bytes)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            replace_file(&temp_path, &self.path).with_context(|| {
                crate::common::i18n::text_with(
                    "domain.tools.store.replace_record",
                    &[("path", &self.path.display().to_string())],
                )
            })?;
            log::info!(
                target: crate::core::logging::event_ids::TOOL_STORE_SAVED,
                "Managed tool records saved"
            );
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        result
    }
}

fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    #[cfg(not(windows))]
    {
        fs::rename(source, destination)
    }
    #[cfg(windows)]
    {
        if !destination.exists() {
            return fs::rename(source, destination);
        }
        let backup = destination.with_extension(format!("backup-{}.tmp", uuid::Uuid::new_v4()));
        fs::rename(destination, &backup)?;
        if let Err(error) = fs::rename(source, destination) {
            let restore_error = fs::rename(&backup, destination).err();
            return Err(restore_error.unwrap_or(error));
        }
        fs::remove_file(backup)
    }
}

fn validate_record(record: &ManagedTool) -> Result<()> {
    safe_binary_name(&record.name)?;
    safe_version_component(&record.version)?;
    crate::binary::Repository::parse(&record.repository).context(crate::common::i18n::text(
        "domain.tools.store.managed.tool.repository.is.invalid",
    ))?;
    if record.repository.trim().is_empty()
        || record.repository.chars().any(char::is_control)
        || record.installed_at.trim().is_empty()
        || record.installed_at.chars().any(char::is_control)
        || record.paths.is_empty()
    {
        bail!(
            "{}",
            crate::common::i18n::text("domain.tools.store.managed.tool.record.is.incomplete")
        );
    }
    let mut unique = std::collections::BTreeSet::new();
    for path in &record.paths {
        if !path.is_absolute() || !unique.insert(path) {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.tools.store.managed.tool.paths.must.be.absolute.and.unique"
                )
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn record(path: PathBuf) -> ManagedTool {
        ManagedTool {
            name: "ripgrep".to_owned(),
            repository: "BurntSushi/ripgrep".to_owned(),
            version: "14.1.0".to_owned(),
            scope: InstallScope::User,
            paths: vec![path],
            installed_at: "2026-12-14T00:00:00Z".to_owned(),
        }
    }

    #[test]
    fn install_records_round_trip_and_exact_recorded_removal() {
        let temp = tempdir().unwrap();
        let store = ManagedToolStore::new(temp.path());
        let path = temp.path().join("bin/rg");
        store.record_install(record(path.clone())).unwrap();
        assert_eq!(
            store.get("ripgrep").unwrap().unwrap().paths,
            vec![path.clone()]
        );
        let mut updated = record(path.clone());
        updated.version = "14.2.0".to_owned();
        store.record_install(updated).unwrap();
        assert_eq!(store.get("ripgrep").unwrap().unwrap().version, "14.2.0");
        assert!(
            store
                .forget_after_removal("ripgrep", &[temp.path().join("bin/other")])
                .is_err()
        );
        store.forget_after_removal("ripgrep", &[path]).unwrap();
        assert!(store.get("ripgrep").unwrap().is_none());
    }

    #[test]
    fn rejects_relative_and_duplicate_install_paths() {
        let temp = tempdir().unwrap();
        let store = ManagedToolStore::new(temp.path());
        assert!(
            store
                .record_install(record(PathBuf::from("bin/rg")))
                .is_err()
        );
        let duplicate = temp.path().join("bin/rg");
        let mut item = record(duplicate.clone());
        item.paths.push(duplicate);
        assert!(store.record_install(item).is_err());
    }
}
