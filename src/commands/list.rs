use crate::commands::Cli;
use crate::common::i18n::{text, text_with};
use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use anyhow::{Context, Result};
use clap::ValueEnum;

#[derive(Debug, Clone, ValueEnum)]
pub enum ListType {
    Installed,
    Available,
}

pub async fn execute(
    list_type: Option<ListType>,
    cli: &Cli,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    let list_type = list_type.unwrap_or(ListType::Installed);

    // Detect platform and get package manager
    let platform_info = PlatformInfo::detect_async().await?;
    let package_manager = PackageManagerFactory::create(&platform_info).context(
        crate::common::i18n::text("commands.list.manager_create_failed"),
    )?;

    match list_type {
        ListType::Installed => {
            output.print_header(&text("commands.list.installed_header"));
            output.info(&text_with(
                "commands.list.installed_from",
                &[("manager", package_manager.name())],
            ));

            match package_manager.list_installed().await {
                Ok(packages) => {
                    if packages.is_empty() {
                        output.warn(&text("commands.list.no_packages"));
                    } else {
                        output.success(&crate::common::i18n::plural(
                            "commands.list.found_installed",
                            packages.len() as f64,
                            &[("count", &output.format_count(packages.len() as u64))],
                        ));

                        // Display packages in a formatted list
                        for (i, pkg) in packages.iter().enumerate() {
                            // Limit to first 50 packages unless verbose
                            if !cli.verbose && i >= 50 {
                                output.info(&crate::common::i18n::plural(
                                    "commands.list.more",
                                    (packages.len() - 50) as f64,
                                    &[(
                                        "count",
                                        &output.format_count((packages.len() - 50) as u64),
                                    )],
                                ));
                                output.info(&text("commands.list.verbose_hint"));
                                break;
                            }

                            let desc = pkg.description.as_deref().unwrap_or("");
                            if desc.is_empty() {
                                output.info(&text_with(
                                    "commands.list.package",
                                    &[("name", &pkg.name), ("version", &pkg.version)],
                                ));
                            } else {
                                // Truncate long descriptions
                                let desc_short = if desc.len() > 60 {
                                    format!("{}...", &desc[..57])
                                } else {
                                    desc.to_string()
                                };
                                output.info(&text_with(
                                    "commands.list.package_description",
                                    &[
                                        ("name", &pkg.name),
                                        ("version", &pkg.version),
                                        ("description", &desc_short),
                                    ],
                                ));
                            }
                        }

                        output.info("");
                        output.info(&crate::common::i18n::plural(
                            "commands.list.total",
                            packages.len() as f64,
                            &[("count", &output.format_count(packages.len() as u64))],
                        ));
                    }
                }
                Err(e) => {
                    output.error(&text_with(
                        "commands.list.failed",
                        &[("reason", &e.to_string())],
                    ));
                    return Err(e);
                }
            }
        }
        ListType::Available => {
            output.print_header(&text("commands.list.available_header"));
            output.info(&text_with(
                "commands.list.manager",
                &[("manager", package_manager.name())],
            ));
            output.info("");
            output.info(&text("commands.list.available_warning"));
            output.info(&text("commands.list.search_hint"));
            output.info(&text("commands.list.examples"));
            output.info(&text("commands.list.example_python"));
            output.info(&text("commands.list.example_web"));
            output.info(&text("commands.list.example_editor"));
        }
    }

    Ok(())
}
