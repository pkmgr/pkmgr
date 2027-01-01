use crate::commands::Cli;
use crate::commands::scope::require_system_scope;
use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use anyhow::{Context, Result};

#[path = "update_preview.rs"]
mod preview;

pub async fn execute(
    packages: Option<Vec<String>>,
    cli: &Cli,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    require_system_scope(cli, &crate::common::i18n::text("commands.update.scope"))?;
    // Detect platform and get package manager
    let platform_info = PlatformInfo::detect_async().await?;
    let package_manager = PackageManagerFactory::create(&platform_info)
        .with_context(|| crate::common::i18n::text("commands.update.manager_create_failed"))?;

    output.debug(&format!(
        "Using package manager: {}",
        package_manager.name()
    ));

    if cli.dry_run {
        return preview::execute(package_manager.name(), packages.as_deref(), output).await;
    }

    match packages {
        Some(packages) if packages.len() == 1 && packages[0] == "all" => {
            output.print_header(&crate::common::i18n::text("commands.update.all_header"));
            // First update package lists/metadata
            output.info(&crate::common::i18n::text("commands.update.update_lists"));
            output
                .with_spinner(
                    &crate::common::i18n::text("commands.update.update_lists_progress"),
                    package_manager.update(),
                )
                .await?;

            // Then upgrade all packages
            output.info(&crate::common::i18n::text("commands.update.upgrading"));
            match output
                .with_spinner(
                    &crate::common::i18n::text("commands.update.upgrading_all_progress"),
                    package_manager.upgrade(None),
                )
                .await
            {
                Ok(result) => {
                    if result.success {
                        output.success(&crate::common::i18n::text_with(
                            "commands.update.success",
                            &[("message", &result.message)],
                        ));
                    } else {
                        output.error(&crate::common::i18n::text_with(
                            "commands.update.failed",
                            &[("message", &result.message)],
                        ));
                        return Err(anyhow::anyhow!(
                            "{}",
                            crate::common::i18n::text("commands.update.failed_error")
                        ));
                    }
                }
                Err(e) => {
                    output.error(&crate::common::i18n::text_with(
                        "commands.update.error",
                        &[("reason", &e.to_string())],
                    ));
                    return Err(e);
                }
            }
        }
        Some(packages) => {
            output.print_header(&crate::common::i18n::text(
                "commands.update.selected_header",
            ));

            // Update package lists first
            output.info(&crate::common::i18n::text("commands.update.update_lists"));
            output
                .with_spinner(
                    &crate::common::i18n::text("commands.update.update_lists_progress"),
                    package_manager.update(),
                )
                .await?;

            for package in &packages {
                match output
                    .with_spinner(
                        &crate::common::i18n::text_with(
                            "commands.update.package_progress",
                            &[("package", package)],
                        ),
                        package_manager.upgrade(Some(std::slice::from_ref(package))),
                    )
                    .await
                {
                    Ok(result) => {
                        if result.success {
                            output.success(&crate::common::i18n::text_with(
                                "commands.update.package_success",
                                &[("package", package)],
                            ));
                        } else {
                            output.error(&crate::common::i18n::text_with(
                                "commands.update.package_failed",
                                &[("package", package), ("reason", &result.message)],
                            ));
                        }
                    }
                    Err(e) => {
                        output.error(&crate::common::i18n::text_with(
                            "commands.update.package_error",
                            &[("package", package), ("reason", &e.to_string())],
                        ));
                    }
                }
            }
        }
        None => {
            output.print_header(&crate::common::i18n::text("commands.update.all_header"));
            // Update package lists
            output.info(&crate::common::i18n::text("commands.update.update_lists"));
            output
                .with_spinner(
                    &crate::common::i18n::text("commands.update.update_lists_progress"),
                    package_manager.update(),
                )
                .await?;

            // Upgrade all packages
            output.info(&crate::common::i18n::text("commands.update.upgrading"));
            match output
                .with_spinner(
                    &crate::common::i18n::text("commands.update.upgrading_all_progress"),
                    package_manager.upgrade(None),
                )
                .await
            {
                Ok(result) => {
                    if result.success {
                        output.success(&crate::common::i18n::text_with(
                            "commands.update.success",
                            &[("message", &result.message)],
                        ));
                    } else {
                        output.error(&crate::common::i18n::text_with(
                            "commands.update.failed",
                            &[("message", &result.message)],
                        ));
                        return Err(anyhow::anyhow!(
                            "{}",
                            crate::common::i18n::text("commands.update.failed_error")
                        ));
                    }
                }
                Err(e) => {
                    output.error(&crate::common::i18n::text_with(
                        "commands.update.error",
                        &[("reason", &e.to_string())],
                    ));
                    return Err(e);
                }
            }
        }
    }

    Ok(())
}
