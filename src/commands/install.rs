use crate::commands::Cli;
use crate::commands::scope::require_system_scope;
use crate::core::config::Config;
use crate::core::normalizer::PackageNormalizer;
use crate::core::platform::PlatformInfo;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use anyhow::{Context, Result};

pub async fn execute(
    packages: Vec<String>,
    cli: &Cli,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    require_system_scope(cli, &crate::common::i18n::text("commands.install.scope"))?;
    if packages.is_empty() {
        output.error(&crate::common::i18n::text("commands.install.no_packages"));
        return Ok(());
    }

    output.print_header(&crate::common::i18n::text("commands.install.header"));

    // Detect platform and get package manager
    let platform_info = PlatformInfo::detect_async().await?;
    output.debug(&format!(
        "Detected platform: {} - {:?}",
        platform_info.os(),
        platform_info.distribution
    ));

    let package_manager = PackageManagerFactory::create(&platform_info)
        .with_context(|| crate::common::i18n::text("commands.install.manager_create_failed"))?;

    output.debug(&format!(
        "Using package manager: {}",
        package_manager.name()
    ));

    // Get the package manager type for normalization
    let pm_type = platform_info
        .primary_package_manager()
        .with_context(|| crate::common::i18n::text("commands.install.manager_unavailable"))?;

    // Initialize normalizer for package name mapping
    let normalizer = PackageNormalizer::new();

    // Track successful and failed installations
    let mut installed = Vec::new();
    let mut failed = Vec::new();

    for package in &packages {
        // Normalize package name for this platform
        let normalized_names = normalizer.normalize(package, pm_type)?;

        if normalized_names.len() > 1
            || (normalized_names.len() == 1 && &normalized_names[0] != package)
        {
            output.debug(&format!(
                "Normalized '{}' to {:?}",
                package, normalized_names
            ));
        }

        // Use the normalized packages (could be multiple)
        let packages_to_use = if normalized_names.is_empty() {
            vec![package.to_string()]
        } else {
            normalized_names
        };

        // Check if already installed
        let is_installed_map = package_manager.is_installed(&packages_to_use).await?;
        let all_installed = packages_to_use
            .iter()
            .all(|p| is_installed_map.get(p) == Some(&true));

        if all_installed {
            output.info(&crate::common::i18n::text_with(
                "commands.install.already_installed",
                &[("package", package)],
            ));
            installed.push(package.clone());
            continue;
        }

        // Attempt installation
        match output
            .with_spinner(
                &crate::common::i18n::text_with(
                    "commands.install.progress",
                    &[("package", package)],
                ),
                package_manager.install(&packages_to_use),
            )
            .await
        {
            Ok(result) => {
                if result.success {
                    output.success(&crate::common::i18n::text_with(
                        "commands.install.success",
                        &[("package", package)],
                    ));
                    installed.push(package.clone());
                } else {
                    output.error(&crate::common::i18n::text_with(
                        "commands.install.failed",
                        &[("package", package), ("reason", &result.message)],
                    ));
                    failed.push(package.clone());
                }
            }
            Err(e) => {
                output.error(&crate::common::i18n::text_with(
                    "commands.install.error",
                    &[("package", package), ("reason", &e.to_string())],
                ));
                failed.push(package.clone());
            }
        }
    }

    // Summary
    output.print_header(&crate::common::i18n::text(
        "commands.install.summary_header",
    ));

    if !installed.is_empty() {
        output.success(&crate::common::i18n::text_with(
            "commands.install.summary_success",
            &[
                ("count", &output.format_count(installed.len() as u64)),
                ("packages", &installed.join(", ")),
            ],
        ));
    }

    if !failed.is_empty() {
        output.error(&crate::common::i18n::text_with(
            "commands.install.summary_failed",
            &[
                ("count", &output.format_count(failed.len() as u64)),
                ("packages", &failed.join(", ")),
            ],
        ));
        return Err(anyhow::anyhow!(
            "{}",
            crate::common::i18n::text("commands.install.failed_error")
        ));
    }

    Ok(())
}
