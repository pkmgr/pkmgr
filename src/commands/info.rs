use crate::commands::Cli;
use crate::common::i18n::{text, text_with};
use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use anyhow::{Context, Result};

pub async fn execute(package: String, _cli: &Cli, _config: &Config, output: &Output) -> Result<()> {
    output.print_header(&text_with("commands.info.header", &[("package", &package)]));

    // Detect platform and get package manager
    let platform_info = PlatformInfo::detect_async().await?;
    let package_manager = PackageManagerFactory::create(&platform_info)
        .with_context(|| text("commands.info.manager_create_failed"))?;

    output.info(&text_with(
        "commands.info.searching",
        &[("manager", package_manager.name())],
    ));

    // Try to get package info
    match package_manager.info(&package).await {
        Ok(Some(info)) => {
            output.success(&text_with("commands.info.found", &[("name", &info.name)]));

            // Display package details
            output.info(&text_with("commands.info.name", &[("name", &info.name)]));
            output.info(&text_with(
                "commands.info.version",
                &[("version", &info.version)],
            ));

            if let Some(description) = &info.description {
                output.info(&text_with(
                    "commands.info.description",
                    &[("description", description)],
                ));
            }

            if let Some(size) = info.size {
                output.info(&text_with(
                    "commands.info.size",
                    &[("size", &output.format_size(size))],
                ));
            }

            output.info(&text_with(
                "commands.info.source",
                &[("source", &info.source)],
            ));
            output.info(&text_with(
                "commands.info.installed",
                &[(
                    "status",
                    &text(if info.installed {
                        "ui.boolean.yes"
                    } else {
                        "ui.boolean.no"
                    }),
                )],
            ));
        }
        Ok(None) => {
            output.warn(&text_with(
                "commands.info.not_found",
                &[("package", &package), ("manager", package_manager.name())],
            ));

            // Try to search for similar packages
            output.info(&text("commands.info.similar_search"));
            match package_manager.search(&package).await {
                Ok(search_result) => {
                    if !search_result.packages.is_empty() {
                        output.info(&text("commands.info.similar_found"));
                        for pkg in search_result.packages.iter().take(5) {
                            let desc = pkg.description.as_deref().unwrap_or("No description");
                            output.info(&text_with(
                                "commands.info.similar_result",
                                &[("name", &pkg.name), ("description", desc)],
                            ));
                        }
                    } else {
                        output.info(&text("commands.info.no_similar"));
                    }
                }
                Err(e) => {
                    output.warn(&text_with(
                        "commands.info.search_failed",
                        &[("reason", &e.to_string())],
                    ));
                }
            }
        }
        Err(e) => {
            output.error(&text_with(
                "commands.info.failed",
                &[("reason", &e.to_string())],
            ));
        }
    }

    Ok(())
}
