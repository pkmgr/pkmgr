use crate::commands::Cli;
use crate::core::config::Config;
use crate::doctor::checker::HealthChecker;
use crate::doctor::diagnostics::Diagnostics;
use crate::doctor::report::{ExportFormat, ReportFormatter};
use crate::ui::output::Output;
use anyhow::Result;

pub async fn execute(
    full: bool,
    packages: bool,
    usb: bool,
    security: bool,
    fix: bool,
    cli: &Cli,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    // Create health checker
    let checker = HealthChecker::new(output.clone(), fix)?;

    // Run appropriate checks
    let report = if full {
        output.section(&crate::common::i18n::text(
            "commands.doctor.full_health_check",
        ));
        checker.check_all().await?
    } else if packages {
        output.section(&crate::common::i18n::text(
            "commands.doctor.package_health_check",
        ));
        checker.check_packages_only().await?
    } else if usb {
        output.section(&crate::common::i18n::text(
            "commands.doctor.usb_health_check",
        ));
        checker.check_usb_only().await?
    } else if security {
        output.section(&crate::common::i18n::text("commands.doctor.security_check"));
        checker.check_security_only().await?
    } else {
        // Default: run standard checks
        output.section(&crate::common::i18n::text("commands.doctor.health_check"));
        checker.check_all().await?
    };

    // Display report
    let formatter = ReportFormatter::new(output.clone());
    formatter.display(&report);

    // Run diagnostics if requested
    if full && output.verbose {
        let diagnostics = Diagnostics::new(output.clone(), fix, cli.dry_run);
        diagnostics.run_diagnostics(&report).await?;
    }

    // Apply fixes if requested
    if fix {
        let diagnostics = Diagnostics::new(output.clone(), fix, cli.dry_run);
        diagnostics.apply_fixes(&report).await?;
    }

    // Export when the optional environment setting is explicitly truthy.
    if report_export_enabled(std::env::var("PKMGR_EXPORT_REPORT").ok().as_deref()) {
        formatter.export(&report, ExportFormat::Markdown, None)?;
    }

    Ok(())
}

fn report_export_enabled(value: Option<&str>) -> bool {
    let Some(value) = value else {
        return false;
    };
    if value.trim().is_empty() {
        return false;
    }
    match crate::core::boolean::parse(value) {
        Some(enabled) => enabled,
        None => {
            log::warn!(
                target: crate::core::logging::event_ids::CONFIG_BOOLEAN_INVALID,
                "Ignoring unrecognized boolean value for PKMGR_EXPORT_REPORT"
            );
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::report_export_enabled;

    #[test]
    fn report_export_environment_uses_shared_boolean_contract() {
        assert!(!report_export_enabled(None));
        assert!(!report_export_enabled(Some("  ")));
        assert!(report_export_enabled(Some("  YeS ")));
        assert!(!report_export_enabled(Some("disabled")));
        assert!(!report_export_enabled(Some("maybe")));
    }
}
