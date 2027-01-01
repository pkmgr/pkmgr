use anyhow::{Context, Result};

use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::core::traits::PackageManager;
use crate::history::{
    EntryKind, OperationStatus, SnapshotEntry, SnapshotId, SnapshotOperation, SnapshotStore,
};
use crate::managers::PackageManagerFactory;
use crate::tools::ManagedToolStore;

pub struct OperationCapture {
    store: SnapshotStore,
    id: SnapshotId,
}

impl OperationCapture {
    pub async fn begin(config: &Config, name: &str, target: Option<String>) -> Result<Self> {
        let platform = PlatformInfo::detect_async().await?;
        let package_manager = PackageManagerFactory::create(&platform)?;
        let mut entries = package_entries(package_manager.as_ref(), &platform).await?;
        let data_dir = config.get_data_dir()?;
        entries.extend(managed_tool_entries(&data_dir)?);
        let mut store = SnapshotStore::open(&data_dir)?;
        let id = store.capture(
            &jiff::Timestamp::now().to_string(),
            &SnapshotOperation {
                name: name.to_owned(),
                target,
                status: OperationStatus::Pending,
                summary: None,
            },
            &entries,
        )?;
        Ok(Self { store, id })
    }

    pub fn finish(mut self, result: &Result<()>) -> Result<()> {
        let (status, summary) = match result {
            Ok(()) => (OperationStatus::Succeeded, "operation succeeded".to_owned()),
            Err(error) => (OperationStatus::Failed, error.to_string()),
        };
        self.store
            .complete_operation(self.id, status, Some(&summary))
    }
}

async fn package_entries(
    package_manager: &dyn PackageManager,
    platform: &PlatformInfo,
) -> Result<Vec<SnapshotEntry>> {
    let architecture = format!("{:?}", platform.architecture).to_ascii_lowercase();
    package_manager
        .list_installed()
        .await
        .with_context(|| format!("list installed packages with {}", package_manager.name()))
        .map(|packages| {
            packages
                .into_iter()
                .map(|package| SnapshotEntry {
                    kind: EntryKind::Package,
                    name: package.name,
                    version: known_value(package.version),
                    manager: package_manager.name().to_owned(),
                    source: known_value(package.source),
                    architecture: Some(architecture.clone()),
                    install_reason: None,
                    explicit: None,
                    dependencies_available: false,
                    dependencies: Vec::new(),
                })
                .collect()
        })
}

fn managed_tool_entries(data_dir: &std::path::Path) -> Result<Vec<SnapshotEntry>> {
    ManagedToolStore::new(data_dir)
        .list()
        .context("list pkmgr-managed tools for package snapshot")
        .map(|tools| {
            tools
                .into_iter()
                .map(|tool| SnapshotEntry {
                    kind: EntryKind::ManagedTool,
                    name: tool.name,
                    version: known_value(tool.version),
                    manager: "pkmgr".to_owned(),
                    source: known_value(tool.repository),
                    architecture: None,
                    install_reason: Some("managed_by_pkmgr".to_owned()),
                    explicit: Some(true),
                    dependencies_available: false,
                    dependencies: Vec::new(),
                })
                .collect()
        })
}

fn known_value(value: String) -> String {
    if value.trim().is_empty() {
        "unknown".to_owned()
    } else {
        value
    }
}
