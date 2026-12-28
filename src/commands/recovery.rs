use crate::commands::Cli;
use crate::common::i18n::{text, text_with};
use crate::core::config::Config;
use crate::core::platform::{Platform, PlatformInfo};
use crate::recovery::{ErrorAnalyzer, ErrorFixer, RecoveryStrategies};
use crate::ui::output::Output;
use anyhow::{Context, Result};
use std::fs;
use std::path::Path;

pub async fn execute(
    auto: bool,
    dry_run: bool,
    last_error: bool,
    _cli: &Cli,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    let platform = Platform::detect()?;

    if last_error {
        // Analyze the last error from log file
        analyze_last_error(auto, dry_run, output, platform).await
    } else {
        // Run general system recovery
        run_system_recovery(auto, dry_run, output, platform).await
    }
}

async fn analyze_last_error(
    auto: bool,
    dry_run: bool,
    output: &Output,
    platform: PlatformInfo,
) -> Result<()> {
    output.section(&text("commands.recovery.analysis_title"));

    // Read last error from log file
    let log_path = last_error_path()?;

    if !log_path.exists() {
        output.info(&text("commands.recovery.no_recent_errors"));
        output.info(&text("commands.recovery.automatic_recovery_hint"));
        return Ok(());
    }

    let error_content =
        fs::read_to_string(&log_path).context(text("commands.recovery.error_log_read_failed"))?;

    // Parse error content
    let lines: Vec<&str> = error_content.lines().collect();
    let stdout = lines
        .iter()
        .find(|l| l.starts_with("STDOUT:"))
        .map(|l| l.trim_start_matches("STDOUT:"))
        .unwrap_or("");
    let stderr = lines
        .iter()
        .find(|l| l.starts_with("STDERR:"))
        .map(|l| l.trim_start_matches("STDERR:"))
        .unwrap_or("");
    let exit_code: i32 = lines
        .iter()
        .find(|l| l.starts_with("EXIT_CODE:"))
        .and_then(|l| l.trim_start_matches("EXIT_CODE:").parse().ok())
        .unwrap_or(1);

    // Analyze error
    let analyzer = ErrorAnalyzer::new(output.clone(), platform);
    let analyses = analyzer.analyze(stdout, stderr, exit_code);

    if analyses.is_empty() {
        output.warn(&text("commands.recovery.no_patterns_matched"));
        output.info(&text("commands.recovery.manual_intervention_hint"));
        return Ok(());
    }

    // Display analysis
    analyzer.display_analysis(&analyses);

    // Apply fixes if requested
    if !dry_run {
        let fixer = ErrorFixer::new(output.clone(), dry_run, auto);

        for analysis in &analyses {
            output.section(&text_with(
                "commands.recovery.applying_fixes",
                &[("pattern", &analysis.matched_pattern.name)],
            ));

            for fix in &analysis.suggested_fixes {
                let applied = fixer.apply_fix(analysis, fix).await?;

                if applied {
                    output.success(&text_with(
                        "commands.recovery.applied_fix",
                        &[("description", &fix.description)],
                    ));
                    // If one fix works, we're done
                    break;
                }
            }
        }
    }

    // Clean up log file after successful recovery
    if !dry_run {
        let _ = fs::remove_file(&log_path);
    }

    Ok(())
}

async fn run_system_recovery(
    auto: bool,
    dry_run: bool,
    output: &Output,
    platform: PlatformInfo,
) -> Result<()> {
    output.section(&text("commands.recovery.system_title"));

    // Display recovery capabilities
    let stats = RecoveryStrategies::get_statistics();
    output.info(&text("commands.recovery.database_title"));
    output.info(&crate::common::i18n::plural(
        "commands.recovery.pattern_total",
        stats.total_patterns as f64,
        &[("count", &output.format_count(stats.total_patterns as u64))],
    ));
    output.info(&crate::common::i18n::plural(
        "commands.recovery.pattern_arch",
        stats.arch_patterns as f64,
        &[("count", &output.format_count(stats.arch_patterns as u64))],
    ));
    output.info(&crate::common::i18n::plural(
        "commands.recovery.pattern_debian",
        stats.debian_patterns as f64,
        &[("count", &output.format_count(stats.debian_patterns as u64))],
    ));
    output.info(&crate::common::i18n::plural(
        "commands.recovery.pattern_fedora",
        stats.fedora_patterns as f64,
        &[("count", &output.format_count(stats.fedora_patterns as u64))],
    ));
    output.info(&crate::common::i18n::plural(
        "commands.recovery.pattern_common",
        stats.common_patterns as f64,
        &[("count", &output.format_count(stats.common_patterns as u64))],
    ));
    output.info(&text_with(
        "commands.recovery.success_rate",
        &[("percent", &format!("{:.0}", stats.success_rate * 100.0))],
    ));

    output.section(&text("commands.recovery.categories_title"));
    for (category, count) in &stats.categories {
        output.info(&crate::common::i18n::plural(
            "commands.recovery.category_count",
            *count as f64,
            &[
                ("category", category),
                ("count", &output.format_count(*count as u64)),
            ],
        ));
    }

    // Check for common issues
    output.section(&text("commands.recovery.common_issues_title"));

    // Check package manager locks
    check_package_locks(output, &platform, auto, dry_run).await?;

    // Check broken dependencies
    check_broken_deps(output, &platform, auto, dry_run).await?;

    // Check repository issues
    check_repo_issues(output, &platform, auto, dry_run).await?;

    // Check disk space
    check_disk_space(output, &platform).await?;

    output.success(&text("commands.recovery.check_complete"));

    Ok(())
}

async fn check_package_locks(
    output: &Output,
    platform: &crate::core::platform::PlatformInfo,
    auto: bool,
    dry_run: bool,
) -> Result<()> {
    output.progress(&text("commands.recovery.checking_locks"));

    let lock_files = match platform.distribution.as_deref().unwrap_or("") {
        dist if dist.contains("ubuntu") || dist.contains("debian") => {
            vec![
                "/var/lib/dpkg/lock-frontend",
                "/var/lib/dpkg/lock",
                "/var/cache/apt/archives/lock",
            ]
        }
        dist if dist.contains("fedora") || dist.contains("centos") || dist.contains("rhel") => {
            vec!["/var/run/yum.pid"]
        }
        dist if dist.contains("arch") || dist.contains("manjaro") => {
            vec!["/var/lib/pacman/db.lck"]
        }
        _ => vec![],
    };

    let mut found_locks = false;
    for lock_file in &lock_files {
        if Path::new(lock_file).exists() {
            output.warn(&text_with(
                "commands.recovery.lock_found",
                &[("path", lock_file)],
            ));
            found_locks = true;
        }
    }

    if found_locks {
        if auto || dry_run {
            output.info(&text("commands.recovery.would_remove_locks"));
        } else {
            output.warn(&text("commands.recovery.locks_detected"));
            output.info(&text("commands.recovery.lock_reason_manager"));
            output.info(&text("commands.recovery.lock_reason_interrupted"));
            output.info(&text("commands.recovery.lock_reason_update"));
            output.info("");
            output.info(&text("commands.recovery.clear_locks_hint"));
        }
    } else {
        output.success(&text("commands.recovery.no_locks"));
    }

    Ok(())
}

async fn check_broken_deps(
    output: &Output,
    platform: &crate::core::platform::PlatformInfo,
    auto: bool,
    dry_run: bool,
) -> Result<()> {
    output.progress(&text("commands.recovery.checking_dependencies"));

    // Platform-specific dependency check commands
    let check_cmd = match platform.distribution.as_deref().unwrap_or("") {
        dist if dist.contains("ubuntu") || dist.contains("debian") => {
            Some(("dpkg", vec!["--audit"]))
        }
        dist if dist.contains("fedora") || dist.contains("centos") || dist.contains("rhel") => {
            Some(("rpm", vec!["-Va", "--nofiles", "--noscripts"]))
        }
        dist if dist.contains("arch") || dist.contains("manjaro") => Some(("pacman", vec!["-Dk"])),
        _ => None,
    };

    if let Some((cmd, args)) = check_cmd {
        let result = std::process::Command::new(cmd)
            .args(&args)
            .output()
            .context(crate::common::i18n::text_with(
                "commands.recovery.failed_to_run_command",
                &[("command", cmd)],
            ))?;

        if !result.status.success() || !result.stdout.is_empty() {
            output.warn(&text("commands.recovery.broken_dependencies"));

            if auto || dry_run {
                output.info(&text("commands.recovery.would_fix_dependencies"));
            } else {
                output.info(&text("commands.recovery.fix_dependencies_hint"));
            }
        } else {
            output.success(&text("commands.recovery.no_broken_dependencies"));
        }
    }

    Ok(())
}

async fn check_repo_issues(
    output: &Output,
    _platform: &PlatformInfo,
    auto: bool,
    dry_run: bool,
) -> Result<()> {
    output.progress(&text("commands.recovery.checking_repositories"));

    // Check for expired GPG keys
    let gpg_check = std::process::Command::new("gpg")
        .args(["--list-keys", "--with-colons"])
        .output();

    if let Ok(result) = gpg_check {
        let output_str = String::from_utf8_lossy(&result.stdout);
        let expired_keys: Vec<&str> = output_str
            .lines()
            .filter(|line| line.contains(":e:"))
            .collect();

        if !expired_keys.is_empty() {
            output.warn(&crate::common::i18n::plural(
                "commands.recovery.expired_keys",
                expired_keys.len() as f64,
                &[("count", &output.format_count(expired_keys.len() as u64))],
            ));

            if auto || dry_run {
                output.info(&text("commands.recovery.would_refresh_keys"));
            } else {
                output.info(&text("commands.recovery.refresh_keys_hint"));
            }
        } else {
            output.success(&text("commands.recovery.valid_keys"));
        }
    }

    Ok(())
}

async fn check_disk_space(output: &Output, _platform: &PlatformInfo) -> Result<()> {
    output.progress(&text("commands.recovery.checking_disk_space"));

    // Get disk usage for key directories
    let paths = vec!["/", "/var", "/tmp", "/home"];
    let mut low_space = false;

    for path in paths {
        if let Ok(stats) = fs2::statvfs(path) {
            let available = stats.available_space();
            let total = stats.total_space();
            let percent_used = ((total - available) as f64 / total as f64 * 100.0) as u8;

            if percent_used > 90 {
                output.warn(&text_with(
                    "commands.recovery.low_disk_space",
                    &[("path", path), ("percent", &percent_used.to_string())],
                ));
                low_space = true;
            }
        }
    }

    if low_space {
        output.info(&text("commands.recovery.clean_cache_hint"));
    } else {
        output.success(&text("commands.recovery.disk_space_ok"));
    }

    Ok(())
}

// Integration point for automatic error recovery
pub async fn recover_from_error(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    command: &str,
    output: &Output,
    config: &Config,
) -> Result<bool> {
    // Save error for later analysis
    save_last_error(stdout, stderr, exit_code, command)?;

    let platform = Platform::detect()?;
    let analyzer = ErrorAnalyzer::new(output.clone(), platform);
    let analyses = analyzer.analyze(stdout, stderr, exit_code);

    if analyses.is_empty() {
        return Ok(false);
    }

    // Only auto-fix safe operations
    let auto_fix = config.defaults.auto_fix;
    let fixer = ErrorFixer::new(output.clone(), false, auto_fix);

    for analysis in &analyses {
        if analyzer.should_auto_fix(analysis) {
            output.info(&text_with(
                "commands.recovery.attempting_auto_recovery",
                &[("pattern", &analysis.matched_pattern.name)],
            ));

            for fix in &analysis.suggested_fixes {
                if fixer.apply_fix(analysis, fix).await? {
                    output.success(&text("commands.recovery.recovered_automatically"));
                    return Ok(true);
                }
            }
        }
    }

    // If we couldn't auto-fix, show analysis to user
    if !analyses.is_empty() {
        output.section(&text("commands.recovery.error_analysis_title"));
        analyzer.display_analysis(&analyses);
        output.info(&text("commands.recovery.apply_suggestions_hint"));
    }

    Ok(false)
}

fn save_last_error(stdout: &str, stderr: &str, exit_code: i32, command: &str) -> Result<()> {
    let log_path = last_error_path()?;
    let data_dir = log_path
        .parent()
        .context(text("commands.recovery.error_path_parent_missing"))?;

    fs::create_dir_all(data_dir)?;
    crate::core::config::set_private_dir(data_dir)?;

    let content = format!(
        "COMMAND:{}\nEXIT_CODE:{}\nSTDOUT:{}\nSTDERR:{}\nTIME:{}",
        command,
        exit_code,
        stdout,
        stderr,
        jiff::Timestamp::now()
    );

    fs::write(&log_path, content)?;
    crate::core::config::set_private_file(&log_path)?;

    Ok(())
}

fn last_error_path() -> Result<std::path::PathBuf> {
    Ok(Config::default_data_dir()?.join("last_error.log"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_error_file_uses_the_stable_application_data_directory() {
        let expected = Config::default_data_dir()
            .expect("stable data directory")
            .join("last_error.log");

        assert_eq!(last_error_path().expect("last error path"), expected);
    }
}
