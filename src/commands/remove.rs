use crate::commands::Cli;
use crate::commands::scope::require_system_scope;
use crate::core::config::Config;
use crate::core::normalizer::PackageNormalizer;
use crate::core::platform::PlatformInfo;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use anyhow::{Context, Result};
use std::io::IsTerminal;

pub async fn execute(
    packages: Vec<String>,
    cli: &Cli,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    require_system_scope(cli, &crate::common::i18n::text("commands.remove.scope"))?;
    if packages.is_empty() {
        output.error(&crate::common::i18n::text("commands.remove.no_packages"));
        return Ok(());
    }

    output.print_header(&crate::common::i18n::text("commands.remove.header"));
    if !cli.yes {
        if !std::io::stdin().is_terminal() {
            anyhow::bail!(
                "{}",
                crate::common::i18n::text("commands.remove.confirmation_required")
            );
        }
        let prompt = output.prompt();
        if !prompt.confirm(&crate::common::i18n::text_with(
            "commands.remove.confirm_prompt",
            &[("packages", &packages.join(", "))],
        ))? {
            output.info(&crate::common::i18n::text("commands.remove.cancelled"));
            return Ok(());
        }
    }

    // Detect platform and get package manager
    let platform_info = PlatformInfo::detect_async().await?;
    let package_manager = PackageManagerFactory::create(&platform_info)
        .with_context(|| crate::common::i18n::text("commands.remove.manager_create_failed"))?;

    output.debug(&format!(
        "Using package manager: {}",
        package_manager.name()
    ));

    // Get the package manager type for normalization
    let pm_type = platform_info
        .primary_package_manager()
        .with_context(|| crate::common::i18n::text("commands.remove.manager_unavailable"))?;

    // Initialize normalizer
    let normalizer = PackageNormalizer::new();

    // Track successful and failed removals
    let mut removed = Vec::new();
    let mut failed = Vec::new();

    for package in &packages {
        // Normalize package name
        let normalized_names = normalizer.normalize(package, pm_type)?;

        let packages_to_use = if normalized_names.is_empty() {
            vec![package.to_string()]
        } else {
            normalized_names
        };

        // Check if installed
        let is_installed_map = package_manager.is_installed(&packages_to_use).await?;
        let any_installed = packages_to_use
            .iter()
            .any(|p| is_installed_map.get(p) == Some(&true));

        if !any_installed {
            output.warn(&crate::common::i18n::text_with(
                "commands.remove.not_installed",
                &[("package", package)],
            ));
            continue;
        }

        // Attempt removal
        match output
            .with_spinner(
                &crate::common::i18n::text_with(
                    "commands.remove.progress",
                    &[("package", package)],
                ),
                package_manager.remove(&packages_to_use),
            )
            .await
        {
            Ok(result) => {
                if result.success {
                    output.success(&crate::common::i18n::text_with(
                        "commands.remove.success",
                        &[("package", package)],
                    ));
                    removed.push(package.clone());
                } else {
                    output.error(&crate::common::i18n::text_with(
                        "commands.remove.failed",
                        &[("package", package), ("reason", &result.message)],
                    ));
                    failed.push(package.clone());
                }
            }
            Err(e) => {
                output.error(&crate::common::i18n::text_with(
                    "commands.remove.error",
                    &[("package", package), ("reason", &e.to_string())],
                ));
                failed.push(package.clone());
            }
        }
    }

    // Summary
    output.print_header(&crate::common::i18n::text("commands.remove.summary_header"));

    if !removed.is_empty() {
        output.success(&crate::common::i18n::text_with(
            "commands.remove.summary_success",
            &[
                ("count", &output.format_count(removed.len() as u64)),
                ("packages", &removed.join(", ")),
            ],
        ));
    }

    if !failed.is_empty() {
        output.error(&crate::common::i18n::text_with(
            "commands.remove.summary_failed",
            &[
                ("count", &output.format_count(failed.len() as u64)),
                ("packages", &failed.join(", ")),
            ],
        ));
        return Err(anyhow::anyhow!(
            "{}",
            crate::common::i18n::text("commands.remove.failed_error")
        ));
    }

    Ok(())
}
