use anyhow::Result;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transaction {
    pub id: String,
    pub timestamp: Timestamp,
    pub operation: String,
    pub status: TransactionStatus,
    pub packages: TransactionPackages,
    pub files: TransactionFiles,
    pub repositories: TransactionRepositories,
    pub config_backup: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TransactionStatus {
    InProgress,
    Completed,
    Failed,
    RollingBack,
    RolledBack,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransactionPackages {
    pub installed: Vec<String>,
    pub removed: Vec<String>,
    pub upgraded: Vec<(String, String)>, // (package, old_version -> new_version)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransactionFiles {
    pub created: Vec<String>,
    pub modified: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransactionRepositories {
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

impl Transaction {
    pub fn new(operation: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            timestamp: Timestamp::now(),
            operation,
            status: TransactionStatus::InProgress,
            packages: TransactionPackages {
                installed: Vec::new(),
                removed: Vec::new(),
                upgraded: Vec::new(),
            },
            files: TransactionFiles {
                created: Vec::new(),
                modified: Vec::new(),
                removed: Vec::new(),
            },
            repositories: TransactionRepositories {
                added: Vec::new(),
                removed: Vec::new(),
            },
            config_backup: HashMap::new(),
        }
    }

    pub async fn save(&self, data_dir: &Path) -> Result<()> {
        let transactions_dir = data_dir.join("transactions");
        tokio::fs::create_dir_all(&transactions_dir).await?;

        let transaction_file = transactions_dir.join(format!("{}.toml", self.id));
        let content = toml::to_string_pretty(self)?;
        tokio::fs::write(transaction_file, content).await?;

        // Also save as current transaction if in progress
        if matches!(self.status, TransactionStatus::InProgress) {
            let current_file = transactions_dir.join("current.toml");
            let content = toml::to_string_pretty(self)?;
            tokio::fs::write(current_file, content).await?;
        }

        Ok(())
    }

    pub async fn load(data_dir: &Path, id: &str) -> Result<Option<Self>> {
        let transaction_file = data_dir.join("transactions").join(format!("{}.toml", id));

        if !transaction_file.exists() {
            return Ok(None);
        }

        let content = tokio::fs::read_to_string(transaction_file).await?;
        let transaction: Transaction = toml::from_str(&content)?;
        Ok(Some(transaction))
    }

    pub async fn load_current(data_dir: &Path) -> Result<Option<Self>> {
        let current_file = data_dir.join("transactions").join("current.toml");

        if !current_file.exists() {
            return Ok(None);
        }

        let content = tokio::fs::read_to_string(current_file).await?;
        let transaction: Transaction = toml::from_str(&content)?;
        Ok(Some(transaction))
    }

    pub fn complete(&mut self) {
        self.status = TransactionStatus::Completed;
    }

    pub fn fail(&mut self) {
        self.status = TransactionStatus::Failed;
    }

    pub fn start_rollback(&mut self) {
        self.status = TransactionStatus::RollingBack;
    }

    pub fn complete_rollback(&mut self) {
        self.status = TransactionStatus::RolledBack;
    }

    pub fn add_installed_package(&mut self, package: String) {
        self.packages.installed.push(package);
    }

    pub fn add_removed_package(&mut self, package: String) {
        self.packages.removed.push(package);
    }

    pub fn add_upgraded_package(
        &mut self,
        package: String,
        old_version: String,
        new_version: String,
    ) {
        self.packages
            .upgraded
            .push((package, format!("{} -> {}", old_version, new_version)));
    }

    pub fn add_created_file(&mut self, file: String) {
        self.files.created.push(file);
    }

    pub fn add_modified_file(&mut self, file: String) {
        self.files.modified.push(file);
    }

    pub fn add_removed_file(&mut self, file: String) {
        self.files.removed.push(file);
    }

    pub fn add_repository(&mut self, repo: String) {
        self.repositories.added.push(repo);
    }

    pub fn remove_repository(&mut self, repo: String) {
        self.repositories.removed.push(repo);
    }

    pub fn backup_config(&mut self, original_path: String, backup_path: String) {
        self.config_backup.insert(original_path, backup_path);
    }
}

pub struct TransactionManager {
    data_dir: PathBuf,
    current_transaction: Option<Transaction>,
}

impl TransactionManager {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            current_transaction: None,
        }
    }

    pub async fn start_transaction(&mut self, operation: String) -> Result<()> {
        // Complete any existing transaction first
        if let Some(mut current) = self.current_transaction.take() {
            current.fail();
            current.save(&self.data_dir).await?;
        }

        // Start new transaction
        let transaction = Transaction::new(operation);
        transaction.save(&self.data_dir).await?;
        self.current_transaction = Some(transaction);

        Ok(())
    }

    pub async fn complete_transaction(&mut self) -> Result<()> {
        if let Some(mut transaction) = self.current_transaction.take() {
            transaction.complete();
            transaction.save(&self.data_dir).await?;

            // Remove current transaction file
            let current_file = self.data_dir.join("transactions").join("current.toml");
            if current_file.exists() {
                tokio::fs::remove_file(current_file).await?;
            }
        }

        Ok(())
    }

    pub async fn fail_transaction(&mut self) -> Result<()> {
        if let Some(mut transaction) = self.current_transaction.take() {
            transaction.fail();
            transaction.save(&self.data_dir).await?;

            let current_file = self.data_dir.join("transactions").join("current.toml");
            let content = toml::to_string_pretty(&transaction)?;
            tokio::fs::write(current_file, content).await?;
        }

        Ok(())
    }

    pub async fn rollback_transaction(&mut self, transaction_id: &str) -> Result<bool> {
        let transaction = Transaction::load(&self.data_dir, transaction_id).await?;

        if transaction.is_some() {
            anyhow::bail!(
                "Transaction rollback is not available because the native package manager does not provide a safe inverse operation"
            )
        }

        Ok(false)
    }

    pub fn current_transaction(&self) -> Option<&Transaction> {
        self.current_transaction.as_ref()
    }

    pub fn current_transaction_mut(&mut self) -> Option<&mut Transaction> {
        self.current_transaction.as_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_transaction_has_valid_identity_and_empty_change_sets() {
        let transaction = Transaction::new("install".to_owned());

        assert!(Uuid::parse_str(&transaction.id).is_ok());
        assert_eq!(transaction.operation, "install");
        assert!(matches!(transaction.status, TransactionStatus::InProgress));
        assert!(transaction.packages.installed.is_empty());
        assert!(transaction.packages.removed.is_empty());
        assert!(transaction.packages.upgraded.is_empty());
        assert!(transaction.files.created.is_empty());
        assert!(transaction.files.modified.is_empty());
        assert!(transaction.files.removed.is_empty());
        assert!(transaction.repositories.added.is_empty());
        assert!(transaction.repositories.removed.is_empty());
        assert!(transaction.config_backup.is_empty());
    }

    #[test]
    fn transaction_mutators_record_each_change() {
        let mut transaction = Transaction::new("update".to_owned());
        transaction.add_installed_package("new-package".to_owned());
        transaction.add_removed_package("old-package".to_owned());
        transaction.add_upgraded_package(
            "existing-package".to_owned(),
            "1.0".to_owned(),
            "2.0".to_owned(),
        );
        transaction.add_created_file("created".to_owned());
        transaction.add_modified_file("modified".to_owned());
        transaction.add_removed_file("removed".to_owned());
        transaction.add_repository("added-repository".to_owned());
        transaction.remove_repository("removed-repository".to_owned());
        transaction.backup_config("original".to_owned(), "backup".to_owned());

        assert_eq!(transaction.packages.installed, ["new-package"]);
        assert_eq!(transaction.packages.removed, ["old-package"]);
        assert_eq!(
            transaction.packages.upgraded,
            [("existing-package".to_owned(), "1.0 -> 2.0".to_owned())]
        );
        assert_eq!(transaction.files.created, ["created"]);
        assert_eq!(transaction.files.modified, ["modified"]);
        assert_eq!(transaction.files.removed, ["removed"]);
        assert_eq!(transaction.repositories.added, ["added-repository"]);
        assert_eq!(transaction.repositories.removed, ["removed-repository"]);
        assert_eq!(transaction.config_backup["original"], "backup");
    }

    #[test]
    fn transaction_status_transitions_are_recorded() {
        let mut transaction = Transaction::new("install".to_owned());

        transaction.complete();
        assert!(matches!(transaction.status, TransactionStatus::Completed));
        transaction.fail();
        assert!(matches!(transaction.status, TransactionStatus::Failed));
        transaction.start_rollback();
        assert!(matches!(transaction.status, TransactionStatus::RollingBack));
        transaction.complete_rollback();
        assert!(matches!(transaction.status, TransactionStatus::RolledBack));
    }

    #[tokio::test]
    async fn save_and_load_round_trip_and_write_current_marker_for_in_progress() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let mut transaction = Transaction::new("install".to_owned());
        transaction.add_installed_package("pkg".to_owned());
        let id = transaction.id.clone();

        transaction
            .save(temp.path())
            .await
            .expect("save transaction");

        let loaded = Transaction::load(temp.path(), &id)
            .await
            .expect("load transaction")
            .expect("transaction exists");
        let current = Transaction::load_current(temp.path())
            .await
            .expect("load current transaction")
            .expect("current transaction exists");
        assert_eq!(loaded.id, id);
        assert_eq!(loaded.packages.installed, ["pkg"]);
        assert!(matches!(current.status, TransactionStatus::InProgress));
    }

    #[tokio::test]
    async fn missing_transaction_files_return_none() {
        let temp = tempfile::tempdir().expect("temporary directory");

        assert!(
            Transaction::load(temp.path(), "missing")
                .await
                .expect("load missing transaction")
                .is_none()
        );
        assert!(
            Transaction::load_current(temp.path())
                .await
                .expect("load missing current transaction")
                .is_none()
        );
    }

    #[tokio::test]
    async fn malformed_transaction_file_returns_parse_error() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let directory = temp.path().join("transactions");
        tokio::fs::create_dir_all(&directory)
            .await
            .expect("transaction directory");
        tokio::fs::write(directory.join("bad.toml"), "not = [valid")
            .await
            .expect("malformed transaction");

        assert!(Transaction::load(temp.path(), "bad").await.is_err());
    }

    #[tokio::test]
    async fn manager_start_complete_and_fail_update_persisted_state() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let mut manager = TransactionManager::new(temp.path().to_path_buf());

        manager
            .start_transaction("install".to_owned())
            .await
            .expect("start transaction");
        let started_id = manager.current_transaction().unwrap().id.clone();
        assert!(
            Transaction::load_current(temp.path())
                .await
                .expect("load current")
                .is_some()
        );

        manager
            .complete_transaction()
            .await
            .expect("complete transaction");
        assert!(manager.current_transaction().is_none());
        assert!(
            Transaction::load_current(temp.path())
                .await
                .expect("load cleared current")
                .is_none()
        );
        let completed = Transaction::load(temp.path(), &started_id)
            .await
            .expect("load completed")
            .expect("completed transaction exists");
        assert!(matches!(completed.status, TransactionStatus::Completed));

        manager
            .start_transaction("remove".to_owned())
            .await
            .expect("start second transaction");
        manager.fail_transaction().await.expect("fail transaction");
        assert!(manager.current_transaction().is_none());
        let failed_current = Transaction::load_current(temp.path())
            .await
            .expect("load failed current")
            .expect("failed current is retained");
        assert!(matches!(failed_current.status, TransactionStatus::Failed));
    }

    #[tokio::test]
    async fn starting_a_transaction_marks_previous_one_failed() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let mut manager = TransactionManager::new(temp.path().to_path_buf());
        manager
            .start_transaction("first".to_owned())
            .await
            .expect("start first transaction");
        let first_id = manager.current_transaction().unwrap().id.clone();

        manager
            .start_transaction("second".to_owned())
            .await
            .expect("start second transaction");

        let first = Transaction::load(temp.path(), &first_id)
            .await
            .expect("load first transaction")
            .expect("first transaction exists");
        let current = manager.current_transaction().expect("current transaction");
        assert!(matches!(first.status, TransactionStatus::Failed));
        assert_eq!(current.operation, "second");
        assert_ne!(current.id, first_id);
    }

    #[tokio::test]
    async fn rollback_returns_false_when_the_transaction_does_not_exist() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let mut manager = TransactionManager::new(temp.path().to_path_buf());

        assert!(
            !manager
                .rollback_transaction("missing")
                .await
                .expect("missing transaction is not rolled back")
        );
    }

    #[tokio::test]
    async fn rollback_of_existing_transaction_reports_unsupported_inverse_operation() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let transaction = Transaction::new("install".to_owned());
        let id = transaction.id.clone();
        transaction
            .save(temp.path())
            .await
            .expect("save transaction");
        let mut manager = TransactionManager::new(temp.path().to_path_buf());

        let error = manager
            .rollback_transaction(&id)
            .await
            .expect_err("rollback must not report success without an inverse operation");
        assert!(error.to_string().contains("native package manager"));
    }

    #[tokio::test]
    async fn manager_operations_without_an_active_transaction_are_noops() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let mut manager = TransactionManager::new(temp.path().to_path_buf());

        manager
            .complete_transaction()
            .await
            .expect("complete without active transaction");
        manager
            .fail_transaction()
            .await
            .expect("fail without active transaction");
        assert!(manager.current_transaction().is_none());
    }

    #[tokio::test]
    async fn save_reports_filesystem_errors() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let data_path = temp.path().join("not-a-directory");
        tokio::fs::write(&data_path, "file")
            .await
            .expect("create conflicting path");
        let transaction = Transaction::new("install".to_owned());

        assert!(transaction.save(&data_path).await.is_err());
    }
}
