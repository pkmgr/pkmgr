use crate::commands::Cli;
use crate::common::i18n::{text, text_with};
use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use anyhow::{Context, Result};

pub async fn execute(query: String, _cli: &Cli, _config: &Config, output: &Output) -> Result<()> {
    output.print_header(&text_with("commands.search.header", &[("query", &query)]));

    // Get platform-appropriate package manager
    let platform_info = PlatformInfo::detect_async().await?;
    let package_manager = PackageManagerFactory::create(&platform_info)
        .with_context(|| text("commands.search.manager_create_failed"))?;

    output.info(&text_with(
        "commands.search.repositories",
        &[("manager", package_manager.name())],
    ));

    // Perform search
    match package_manager.search(&query).await {
        Ok(search_result) => {
            if search_result.packages.is_empty() {
                output.warn(&text_with(
                    "commands.search.no_results",
                    &[("query", &query)],
                ));
                output.info(&text("commands.search.no_results_hint"));
            } else {
                output.success(&crate::common::i18n::plural(
                    "commands.search.found",
                    search_result.total_count as f64,
                    &[(
                        "count",
                        &output.format_count(search_result.total_count as u64),
                    )],
                ));

                for (i, package) in search_result.packages.iter().enumerate() {
                    if i >= 10 {
                        // Limit display to first 10 results
                        output.info(&crate::common::i18n::plural(
                            "commands.search.more",
                            (search_result.total_count - 10) as f64,
                            &[(
                                "count",
                                &output.format_count((search_result.total_count - 10) as u64),
                            )],
                        ));
                        break;
                    }

                    let desc = package
                        .description
                        .as_deref()
                        .unwrap_or("No description available");
                    let status = if package.installed {
                        text("commands.search.installed_suffix")
                    } else {
                        String::new()
                    };
                    output.info(&text_with(
                        "commands.search.result",
                        &[
                            ("name", &package.name),
                            ("version", &package.version),
                            ("status", &status),
                            ("description", desc),
                        ],
                    ));
                }

                if search_result.total_count > 10 {
                    output.info(&text("commands.search.info_hint"));
                }
            }
        }
        Err(e) => {
            output.error(&text_with(
                "commands.search.failed",
                &[("reason", &e.to_string())],
            ));
            output.info(&text("commands.search.failure_hint"));
        }
    }

    Ok(())
}
