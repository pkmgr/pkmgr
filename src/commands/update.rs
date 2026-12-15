use crate::commands::Cli;
use crate::commands::scope::require_system_scope;
use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use anyhow::{Context, Result};

pub async fn execute(
    packages: Option<Vec<String>>,
    cli: &Cli,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    require_system_scope(cli, "Package updates")?;
    // Detect platform and get package manager
    let platform_info = PlatformInfo::detect_async().await?;
    let package_manager = PackageManagerFactory::create(&platform_info)
        .context("Failed to create package manager")?;

    output.debug(&format!(
        "Using package manager: {}",
        package_manager.name()
    ));

    match packages {
        Some(packages) if packages.len() == 1 && packages[0] == "all" => {
            output.print_header("🔄 Updating All Packages");
            // First update package lists/metadata
            output.info("📥 Updating package lists...");
            output
                .with_spinner("Updating package lists", package_manager.update())
                .await?;

            // Then upgrade all packages
            output.info("⬆️  Upgrading packages...");
            match output
                .with_spinner("Upgrading all packages", package_manager.upgrade(None))
                .await
            {
                Ok(result) => {
                    if result.success {
                        output.success(&format!("✅ {}", result.message));
                    } else {
                        output.error(&format!("❌ {}", result.message));
                        return Err(anyhow::anyhow!("Update failed"));
                    }
                }
                Err(e) => {
                    output.error(&format!("❌ Update failed: {}", e));
                    return Err(e);
                }
            }
        }
        Some(packages) => {
            output.print_header("🔄 Updating Specific Packages");

            // Update package lists first
            output.info("📥 Updating package lists...");
            output
                .with_spinner("Updating package lists", package_manager.update())
                .await?;

            for package in &packages {
                match output
                    .with_spinner(
                        &format!("Updating {package}"),
                        package_manager.upgrade(Some(std::slice::from_ref(package))),
                    )
                    .await
                {
                    Ok(result) => {
                        if result.success {
                            output.success(&format!("✅ Updated {}", package));
                        } else {
                            output.error(&format!(
                                "❌ Failed to update {}: {}",
                                package, result.message
                            ));
                        }
                    }
                    Err(e) => {
                        output.error(&format!("❌ Error updating {}: {}", package, e));
                    }
                }
            }
        }
        None => {
            output.print_header("🔄 Updating All Packages");
            // Update package lists
            output.info("📥 Updating package lists...");
            output
                .with_spinner("Updating package lists", package_manager.update())
                .await?;

            // Upgrade all packages
            output.info("⬆️  Upgrading packages...");
            match output
                .with_spinner("Upgrading all packages", package_manager.upgrade(None))
                .await
            {
                Ok(result) => {
                    if result.success {
                        output.success(&format!("✅ {}", result.message));
                    } else {
                        output.error(&format!("❌ {}", result.message));
                        return Err(anyhow::anyhow!("Update failed"));
                    }
                }
                Err(e) => {
                    output.error(&format!("❌ Update failed: {}", e));
                    return Err(e);
                }
            }
        }
    }

    Ok(())
}
