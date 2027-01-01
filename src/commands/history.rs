use anyhow::{Context, Result, bail};
use clap::Subcommand;

use crate::core::config::Config;
use crate::history::{EntryKind, HistoryFilter, OperationStatus, SnapshotId, SnapshotStore};
use crate::ui::output::Output;

#[derive(Clone, Debug, Subcommand)]
pub enum HistoryAction {
    /// Compare two recorded package snapshots
    Compare { older: String, newer: String },
}

pub fn execute(
    query: Option<String>,
    package: Option<String>,
    source: Option<String>,
    since: Option<String>,
    until: Option<String>,
    action: Option<HistoryAction>,
    config: &Config,
    output: &Output,
) -> Result<()> {
    let store = SnapshotStore::open(&config.get_data_dir()?)?;
    match action {
        Some(HistoryAction::Compare { older, newer }) => compare(&store, &older, &newer, output),
        None => {
            let summaries = store.list(&HistoryFilter {
                query,
                package,
                source,
                since,
                until,
            })?;
            if summaries.is_empty() {
                output.info(&crate::common::i18n::text("commands.history.empty"));
                return Ok(());
            }
            let rows = summaries
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    vec![
                        (index + 1).to_string(),
                        item.captured_at.clone(),
                        operation_label(
                            item.operation.name.as_str(),
                            item.operation.target.as_deref(),
                        ),
                        status_label(&item.operation.status),
                        item.entry_count.to_string(),
                    ]
                })
                .collect::<Vec<_>>();
            output.print_table(
                &[
                    &crate::common::i18n::text("commands.history.ordinal"),
                    &crate::common::i18n::text("commands.history.captured_at"),
                    &crate::common::i18n::text("commands.history.operation"),
                    &crate::common::i18n::text("commands.history.status_header"),
                    &crate::common::i18n::text("commands.history.entries"),
                ],
                &rows,
            );
            Ok(())
        }
    }
}

fn compare(store: &SnapshotStore, older: &str, newer: &str, output: &Output) -> Result<()> {
    let older = resolve_snapshot(store, older)?;
    let newer = resolve_snapshot(store, newer)?;
    let diff = store.compare(older, newer)?;
    let mut rows = Vec::new();
    for entry in &diff.added {
        rows.push(change_row(
            "added",
            &entry.name,
            "",
            &entry.version,
            &entry.manager,
        ));
    }
    for entry in &diff.removed {
        rows.push(change_row(
            "removed",
            &entry.name,
            &entry.version,
            "",
            &entry.manager,
        ));
    }
    for change in &diff.changed {
        rows.push(change_row(
            "changed",
            &change.after.name,
            &change.before.version,
            &change.after.version,
            &change.after.manager,
        ));
    }
    if rows.is_empty() {
        output.info(&crate::common::i18n::text(
            "commands.history.compare.no_changes",
        ));
        return Ok(());
    }
    output.print_table(
        &[
            &crate::common::i18n::text("commands.history.change"),
            &crate::common::i18n::text("commands.history.package"),
            &crate::common::i18n::text("commands.history.before"),
            &crate::common::i18n::text("commands.history.after"),
            &crate::common::i18n::text("commands.history.source"),
        ],
        &rows,
    );
    Ok(())
}

fn change_row(kind: &str, name: &str, before: &str, after: &str, manager: &str) -> Vec<String> {
    vec![
        crate::common::i18n::text(&format!("commands.history.change_type.{kind}")),
        name.to_owned(),
        before.to_owned(),
        after.to_owned(),
        manager.to_owned(),
    ]
}

fn operation_label(name: &str, target: Option<&str>) -> String {
    target.map_or_else(|| name.to_owned(), |target| format!("{name} {target}"))
}

fn status_label(status: &OperationStatus) -> String {
    let key = match status {
        OperationStatus::Pending => "pending",
        OperationStatus::Succeeded => "succeeded",
        OperationStatus::Failed => "failed",
    };
    crate::common::i18n::text(&format!("commands.history.status.{key}"))
}

pub fn resolve_snapshot(store: &SnapshotStore, selector: &str) -> Result<SnapshotId> {
    if selector.bytes().all(|byte| byte.is_ascii_digit()) {
        let ordinal = selector
            .parse::<usize>()
            .context("snapshot ordinal must be a positive integer")?;
        if ordinal == 0 {
            bail!(
                "{}",
                crate::common::i18n::text("commands.history.invalid_ordinal")
            );
        }
        let summaries = store.list(&HistoryFilter::default())?;
        return summaries
            .get(ordinal - 1)
            .map(|summary| summary.id)
            .ok_or_else(|| {
                anyhow::anyhow!(crate::common::i18n::text_with(
                    "commands.history.ordinal_not_found",
                    &[("ordinal", selector)],
                ))
            });
    }
    let matches = store.find_by_timestamp(selector)?;
    match matches.as_slice() {
        [summary] => Ok(summary.id),
        [] => bail!(
            "{}",
            crate::common::i18n::text_with(
                "commands.history.timestamp_not_found",
                &[("timestamp", selector)],
            )
        ),
        _ => bail!(
            "{}",
            crate::common::i18n::text_with(
                "commands.history.timestamp_ambiguous",
                &[("timestamp", selector)],
            )
        ),
    }
}

pub fn package_entries(snapshot: &crate::history::Snapshot) -> Vec<&crate::history::SnapshotEntry> {
    snapshot
        .entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::Package)
        .collect()
}
