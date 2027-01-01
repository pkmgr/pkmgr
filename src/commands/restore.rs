use std::collections::{BTreeMap, BTreeSet};
use std::io::IsTerminal;

use anyhow::{Context, Result, bail};

use crate::commands::Cli;
use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::history::{EntryKind, SnapshotEntry, SnapshotStore};
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;

#[derive(Debug)]
struct UnavailableVersion {
    name: String,
    requested: String,
    available: String,
}

pub async fn execute(
    selector: Option<String>,
    packages: Vec<String>,
    cli: &Cli,
    config: &Config,
    output: &Output,
) -> Result<()> {
    let store = SnapshotStore::open(&config.get_data_dir()?)?;
    let selector = selector.unwrap_or_else(|| "1".to_owned());
    let snapshot_id = crate::commands::history::resolve_snapshot(&store, &selector)?;
    let snapshot = store
        .get(snapshot_id)?
        .with_context(|| crate::common::i18n::text("commands.restore.snapshot_not_found"))?;
    let selected = packages
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    let platform = PlatformInfo::detect_async().await?;
    let package_manager = PackageManagerFactory::create(&platform)?;
    let installed = package_manager.list_installed().await?;
    let current = installed
        .into_iter()
        .map(|entry| (entry.name.to_ascii_lowercase(), entry))
        .collect::<BTreeMap<_, _>>();
    let target = snapshot
        .entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::Package)
        .filter(|entry| selected.is_empty() || selected.contains(&entry.name.to_ascii_lowercase()))
        .map(|entry| (entry.name.to_ascii_lowercase(), entry))
        .collect::<BTreeMap<_, _>>();

    if !selected.is_empty() {
        for name in &selected {
            if !target.contains_key(name) && !current.contains_key(name) {
                bail!(
                    "{}",
                    crate::common::i18n::text_with(
                        "commands.restore.package_not_found",
                        &[("package", name)],
                    )
                );
            }
        }
    }

    let mut installs = Vec::new();
    let mut unavailable = Vec::new();
    for (name, entry) in &target {
        let current_version = current.get(name).map(|info| info.version.as_str());
        if current_version == Some(entry.version.as_str()) {
            continue;
        }
        match package_manager.info(&entry.name).await? {
            Some(available) if available.version == entry.version => installs.push(*entry),
            Some(available) => unavailable.push(UnavailableVersion {
                name: entry.name.clone(),
                requested: entry.version.clone(),
                available: available.version,
            }),
            None => unavailable.push(UnavailableVersion {
                name: entry.name.clone(),
                requested: entry.version.clone(),
                available: crate::common::i18n::text("commands.restore.version_unavailable"),
            }),
        }
    }
    let removals = current
        .iter()
        .filter(|(name, _)| {
            (selected.is_empty() || selected.contains(*name)) && !target.contains_key(*name)
        })
        .map(|(_, info)| info.name.clone())
        .collect::<Vec<_>>();

    display_plan(&installs, &removals, &unavailable, output);
    if cli.dry_run || (installs.is_empty() && removals.is_empty()) {
        return Ok(());
    }
    if !cli.yes {
        if !std::io::stdin().is_terminal() {
            bail!(
                "{}",
                crate::common::i18n::text("commands.restore.confirmation_required")
            );
        }
        if !output.prompt().confirm(&crate::common::i18n::text(
            "commands.restore.confirm_prompt",
        ))? {
            output.info(&crate::common::i18n::text("commands.restore.cancelled"));
            return Ok(());
        }
    }

    if !installs.is_empty() {
        let names = installs
            .iter()
            .map(|entry| entry.name.clone())
            .collect::<Vec<_>>();
        let result = package_manager.install(&names).await?;
        if !result.success {
            bail!("{}", result.message);
        }
    }
    if !removals.is_empty() {
        let result = package_manager.remove(&removals).await?;
        if !result.success {
            bail!("{}", result.message);
        }
    }
    output.success(&crate::common::i18n::text("commands.restore.completed"));
    Ok(())
}

fn display_plan(
    installs: &[&SnapshotEntry],
    removals: &[String],
    unavailable: &[UnavailableVersion],
    output: &Output,
) {
    let mut rows = Vec::new();
    rows.extend(installs.iter().map(|entry| {
        vec![
            crate::common::i18n::text("commands.restore.plan.install"),
            entry.name.clone(),
            entry.version.clone(),
            entry.source.clone(),
        ]
    }));
    rows.extend(removals.iter().map(|name| {
        vec![
            crate::common::i18n::text("commands.restore.plan.remove"),
            name.clone(),
            String::new(),
            String::new(),
        ]
    }));
    rows.extend(unavailable.iter().map(|entry| {
        vec![
            crate::common::i18n::text("commands.restore.plan.unavailable"),
            entry.name.clone(),
            entry.requested.clone(),
            entry.available.clone(),
        ]
    }));
    if rows.is_empty() {
        output.info(&crate::common::i18n::text("commands.restore.no_changes"));
        return;
    }
    output.print_table(
        &[
            &crate::common::i18n::text("commands.restore.plan.action"),
            &crate::common::i18n::text("commands.restore.plan.package"),
            &crate::common::i18n::text("commands.restore.plan.version"),
            &crate::common::i18n::text("commands.restore.plan.source_or_available"),
        ],
        &rows,
    );
}
