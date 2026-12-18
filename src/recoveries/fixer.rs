use super::{ErrorAnalysis, FixStrategy, FixSuggestion, RiskLevel};
use crate::core::platform::Platform;
use crate::core::process::Command as AsyncCommand;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use crate::ui::prompt::Prompt;
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::process::Command;

pub struct ErrorFixer {
    output: Output,
    prompt: Prompt,
    dry_run: bool,
    auto_fix: bool,
}

impl ErrorFixer {
    pub fn new(output: Output, dry_run: bool, auto_fix: bool) -> Self {
        let prompt = output.prompt();
        Self {
            output,
            prompt,
            dry_run,
            auto_fix,
        }
    }

    /// Apply a fix for an error
    pub async fn apply_fix(&self, analysis: &ErrorAnalysis, fix: &FixSuggestion) -> Result<bool> {
        // Check if we should proceed
        if !self.should_apply_fix(fix)? {
            return Ok(false);
        }

        self.output
            .progress(&format!("Applying fix: {}", fix.description));

        if self.dry_run {
            self.output.info("Dry run mode - would execute:");
            self.display_fix_strategy(&fix.strategy, &analysis.extracted_data);
            return Ok(false);
        }

        // Apply the fix strategy
        let success = self
            .execute_strategy(&fix.strategy, &analysis.extracted_data)
            .await?;

        if success {
            self.output.success("Fix applied successfully");
        } else {
            self.output.error("Fix failed to resolve the issue");
        }

        Ok(success)
    }

    /// Check if we should apply a fix
    fn should_apply_fix(&self, fix: &FixSuggestion) -> Result<bool> {
        // In auto-fix mode, only apply safe fixes
        if self.auto_fix {
            return Ok(fix.risk_level <= RiskLevel::Low);
        }

        // Otherwise prompt user
        match fix.risk_level {
            RiskLevel::Safe => Ok(true),
            RiskLevel::Low => {
                self.output
                    .warn(&format!("This fix has low risk: {}", fix.description));
                self.prompt.confirm("Apply this fix?")
            }
            RiskLevel::Medium => {
                self.output
                    .warn(&format!("⚡ This fix has medium risk: {}", fix.description));
                self.output
                    .warn("The operation is reversible but may modify system state");
                self.prompt.confirm("Apply this fix?")
            }
            RiskLevel::High => {
                self.output
                    .error(&format!("🔥 This fix has HIGH RISK: {}", fix.description));
                self.output
                    .error("This operation may cause system instability");

                if !self.prompt.confirm("Are you sure you want to proceed?")? {
                    return Ok(false);
                }

                self.output.error("Type 'YES' in capitals to confirm:");
                let confirm = self.prompt.input("")?;
                Ok(confirm == "YES")
            }
        }
    }

    /// Execute a fix strategy
    async fn execute_strategy(
        &self,
        strategy: &FixStrategy,
        data: &HashMap<String, String>,
    ) -> Result<bool> {
        match strategy {
            FixStrategy::Command(args) => self.execute_command(args, data),

            FixStrategy::CommandSequence(commands) => {
                for args in commands {
                    if !self.execute_command(args, data)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }

            FixStrategy::BuiltIn(name) => self.execute_builtin(name, data).await,

            FixStrategy::Rebuild { package } => {
                let package = self.substitute_variables(package, data);
                self.rebuild_package(&package).await
            }

            FixStrategy::ForceOverwrite { patterns } => self.force_overwrite(patterns, data).await,

            FixStrategy::CleanRetry {
                clean_commands,
                retry_original,
            } => {
                let mut executed = 0;
                for args in clean_commands {
                    if !self.execute_command(args, data)? {
                        return Ok(false);
                    }
                    executed += 1;
                }

                if *retry_original {
                    return finish_clean_retry(executed, true);
                }
                finish_clean_retry(executed, false)
            }

            FixStrategy::UpdateComponent { component } => {
                let component = self.substitute_variables(component, data);
                self.update_component(&component).await
            }

            FixStrategy::Reconfigure { service } => {
                let service = self.substitute_variables(service, data);
                self.reconfigure_service(&service).await
            }

            FixStrategy::EnvironmentFix {
                variables,
                permanent,
            } => self.fix_environment(variables, *permanent),

            FixStrategy::Custom(name) => {
                bail!(
                    "Custom fix '{}' has no registered safe implementation",
                    name
                )
            }
        }
    }

    /// Execute a single command
    fn execute_command(&self, args: &[String], data: &HashMap<String, String>) -> Result<bool> {
        let args = prepare_command_args(args, data, |template, values| {
            self.substitute_variables(template, values)
        })?;
        if args.is_empty() {
            return Ok(false);
        }

        self.output.info(&format!("Executing command: {}", args[0]));

        let output = Command::new(&args[0])
            .args(&args[1..])
            .output()
            .context("Failed to execute command")?;

        Ok(output.status.success())
    }

    /// Execute built-in fix function
    async fn execute_builtin(&self, name: &str, data: &HashMap<String, String>) -> Result<bool> {
        match name {
            "retry_with_sudo" => bail!(
                "The original command is unavailable to recovery. Rerun it explicitly with the platform's administrator mechanism; pkmgr will not elevate it automatically."
            ),

            "clear_locks" => self.clear_package_locks().await,

            "fix_404_repos" => self.fix_404_repositories().await,

            "install_build_tools" => self.install_build_tools().await,

            "find_and_install_library" => {
                if let Some(library) = data.get("library") {
                    self.find_and_install_library(library).await
                } else {
                    bail!("The detected missing library name is unavailable")
                }
            }

            "cleanup_disk_space" => self.cleanup_disk_space().await,

            "retry_with_timeout" => bail!(
                "The original command and timeout are unavailable to recovery. Rerun the original operation with a longer timeout."
            ),

            "suggest_env_var" => {
                if let Some(var) = data.get("variable") {
                    self.output
                        .info(&format!("Set environment variable: export {}=<value>", var));
                }
                Ok(false)
            }

            "switch_python_version" => {
                if let Some(version) = data.get("version") {
                    self.output.info(&format!(
                        "Switch to Python {}: pkmgr python use {}",
                        version, version
                    ));
                }
                Ok(false)
            }

            "switch_node_version" => {
                if let Some(version) = data.get("version") {
                    self.output.info(&format!(
                        "Switch to Node.js {}: pkmgr node use {}",
                        version, version
                    ));
                }
                Ok(false)
            }

            _ => {
                bail!("Unknown built-in fix: {}", name)
            }
        }
    }

    /// Clear package manager locks
    async fn clear_package_locks(&self) -> Result<bool> {
        bail!(
            "Package manager lock files are not removed automatically; verify no package operation is active and consult your distribution's recovery guidance"
        )
    }

    /// Fix 404 repositories
    async fn fix_404_repositories(&self) -> Result<bool> {
        bail!(
            "A 404 repository source cannot be replaced safely without knowing the intended distribution release. Review `pkmgr repos list`, correct or remove the obsolete source, then run `pkmgr repos update`."
        )
    }

    /// Install build tools
    async fn install_build_tools(&self) -> Result<bool> {
        let platform = Platform::detect()?;
        let manager = platform
            .primary_package_manager()
            .map(|manager| manager.to_string())
            .unwrap_or_default();
        let (program, args) = build_tools_command(&manager)?;
        run_native_command(&self.output, program, args, "Installing build tools").await
    }

    /// Find and install missing library
    async fn find_and_install_library(&self, library: &str) -> Result<bool> {
        if !safe_package_identifier(library) {
            bail!("The detected library name is not a valid package search term")
        }
        self.output
            .progress("Searching for a package providing the missing library...");
        let platform = Platform::detect()?;
        let manager = PackageManagerFactory::create(&platform)?;
        let results = manager.search(library).await?;
        let packages: Vec<_> = results
            .packages
            .into_iter()
            .filter(|package| safe_package_identifier(&package.name))
            .collect();
        if packages.is_empty() {
            bail!("No package was found for the detected missing library")
        }

        let labels: Vec<String> = packages
            .iter()
            .map(|package| match &package.description {
                Some(description) => format!("{} — {}", package.name, description),
                None => package.name.clone(),
            })
            .collect();
        let selected = self
            .prompt
            .select("Select the package to install", &labels)?;
        let package = packages
            .get(selected)
            .ok_or_else(|| anyhow::anyhow!("No package was selected"))?;
        if !self.prompt.confirm(&format!(
            "Install {} using {}?",
            package.name,
            manager.name()
        ))? {
            return Ok(false);
        }
        let install_result = manager.install(std::slice::from_ref(&package.name)).await?;
        if !install_result.success {
            bail!("The native package manager did not install the selected package")
        }
        Ok(true)
    }

    /// Clean up disk space
    async fn cleanup_disk_space(&self) -> Result<bool> {
        let platform = Platform::detect()?;
        let manager = platform
            .primary_package_manager()
            .map(|manager| manager.to_string())
            .unwrap_or_default();
        let (program, args) = cleanup_command(&manager)?;
        run_native_command(
            &self.output,
            program,
            args,
            "Cleaning the native package cache",
        )
        .await
    }

    /// Rebuild a package
    async fn rebuild_package(&self, package: &str) -> Result<bool> {
        bail!(
            "The installed package manager does not expose a portable rebuild operation for '{}'; use its documented rebuild workflow.",
            package
        )
    }

    /// Force overwrite files
    async fn force_overwrite(
        &self,
        patterns: &[String],
        _data: &HashMap<String, String>,
    ) -> Result<bool> {
        bail!(
            "Force-overwriting package files is not performed automatically (patterns: {}). Resolve the conflict with the native package manager's documented command.",
            patterns.len()
        )
    }

    /// Update a system component
    async fn update_component(&self, component: &str) -> Result<bool> {
        if component != "keyring" {
            bail!("No safe recovery action is defined for component '{component}'")
        }
        let platform = Platform::detect()?;
        let manager = platform
            .primary_package_manager()
            .map(|manager| manager.to_string())
            .unwrap_or_default();
        if manager != "pacman" {
            bail!("Automatic keyring recovery is supported only for pacman systems")
        }
        run_native_command(
            &self.output,
            "pacman",
            &["-S", "--needed", "--noconfirm", "archlinux-keyring"],
            "Updating the Arch Linux keyring",
        )
        .await
    }

    /// Reconfigure a service
    async fn reconfigure_service(&self, service: &str) -> Result<bool> {
        if !safe_package_identifier(service) {
            bail!("The detected service/package name is not valid")
        }
        let platform = Platform::detect()?;
        let manager = platform
            .primary_package_manager()
            .map(|manager| manager.to_string())
            .unwrap_or_default();
        if manager != "apt" {
            bail!("Service reconfiguration is supported only for APT-based systems")
        }
        let status = Command::new("dpkg-reconfigure")
            .arg(service)
            .status()
            .context("Failed to reconfigure the requested package")?;
        if !status.success() {
            bail!("Reconfiguring the requested package failed");
        }
        Ok(true)
    }

    /// Fix environment variables
    fn fix_environment(
        &self,
        variables: &HashMap<String, String>,
        _permanent: bool,
    ) -> Result<bool> {
        if variables.is_empty() {
            return Ok(false);
        }
        bail!(
            "Environment changes cannot be applied to the parent shell by a child process; export the suggested values in your shell"
        )
    }

    /// Substitute variables in strings
    fn substitute_variables(&self, template: &str, data: &HashMap<String, String>) -> String {
        let mut result = template.to_string();

        for (key, value) in data {
            result = result.replace(&format!("{{{}}}", key), value);
        }

        result
    }

    /// Display what a fix strategy would do
    fn display_fix_strategy(&self, strategy: &FixStrategy, data: &HashMap<String, String>) {
        match strategy {
            FixStrategy::Command(args) => {
                let args: Vec<String> = args
                    .iter()
                    .map(|arg| self.substitute_variables(arg, data))
                    .collect();
                self.output.info(&format!("  Execute: {}", args.join(" ")));
            }

            FixStrategy::CommandSequence(commands) => {
                for args in commands {
                    let args: Vec<String> = args
                        .iter()
                        .map(|arg| self.substitute_variables(arg, data))
                        .collect();
                    self.output.info(&format!("  Execute: {}", args.join(" ")));
                }
            }

            FixStrategy::BuiltIn(name) => {
                self.output.info(&format!("  Run built-in fix: {}", name));
            }

            _ => {
                self.output
                    .info(&format!("  Apply fix strategy: {:?}", strategy));
            }
        }
    }
}

fn prepare_command_args<F>(
    args: &[String],
    data: &HashMap<String, String>,
    substitute: F,
) -> Result<Vec<String>>
where
    F: Fn(&str, &HashMap<String, String>) -> String,
{
    if args.is_empty() {
        return Ok(Vec::new());
    }
    let prepared: Vec<String> = args.iter().map(|arg| substitute(arg, data)).collect();
    if prepared.iter().any(|arg| is_shell_operator(arg)) {
        bail!("Recovery commands cannot contain shell operators")
    }
    Ok(prepared)
}

fn is_shell_operator(arg: &str) -> bool {
    matches!(arg, "|" | "||" | "&&" | ";" | ">" | ">>" | "<" | "<<")
}

fn build_tools_command(manager: &str) -> Result<(&'static str, &'static [&'static str])> {
    match manager {
        "apt" => Ok(("apt-get", &["install", "-y", "build-essential"])),
        "dnf" => Ok(("dnf", &["-y", "group", "install", "Development Tools"])),
        "yum" => Ok(("yum", &["-y", "groupinstall", "Development Tools"])),
        "pacman" => Ok(("pacman", &["-S", "--needed", "--noconfirm", "base-devel"])),
        _ => bail!("Build-tool installation is not supported for package manager '{manager}'"),
    }
}

fn cleanup_command(manager: &str) -> Result<(&'static str, &'static [&'static str])> {
    match manager {
        "apt" => Ok(("apt-get", &["clean"])),
        "dnf" => Ok(("dnf", &["clean", "packages"])),
        "yum" => Ok(("yum", &["clean", "packages"])),
        "pacman" => Ok(("pacman", &["-Sc", "--noconfirm"])),
        _ => bail!("Native package-cache cleanup is not supported for '{manager}'"),
    }
}

fn safe_package_identifier(identifier: &str) -> bool {
    let mut bytes = identifier.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && bytes.all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'+' | b':')
        })
}

fn finish_clean_retry(executed_steps: usize, retry_original: bool) -> Result<bool> {
    if retry_original {
        bail!("Recovery has no original command context to retry")
    }
    Ok(executed_steps > 0)
}

async fn run_native_command(
    output: &Output,
    program: &str,
    args: &[&str],
    action: &str,
) -> Result<bool> {
    output
        .with_spinner(action, async {
            let result = AsyncCommand::new(program)
                .args(args)
                .output()
                .await
                .with_context(|| {
                    format!("{action}; run the native command explicitly if required")
                })?;
            if !result.status.success() {
                let details = if result.stderr.is_empty() {
                    String::from_utf8_lossy(&result.stdout)
                } else {
                    String::from_utf8_lossy(&result.stderr)
                };
                let details = details.trim();
                if details.is_empty() {
                    bail!("{action} failed in the native package manager");
                }
                bail!("{action} failed in the native package manager: {}", details);
            }
            Ok::<bool, anyhow::Error>(true)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recovery::{
        ErrorAnalysis, ErrorCategory, ErrorPattern, ErrorSeverity, FixSuggestion,
    };

    fn fixer(dry_run: bool, auto_fix: bool) -> ErrorFixer {
        ErrorFixer::new(Output::new("never".to_string(), false), dry_run, auto_fix)
    }

    fn suggestion(strategy: FixStrategy, risk_level: RiskLevel) -> FixSuggestion {
        FixSuggestion {
            description: "test fix".to_string(),
            strategy,
            estimated_success: 0.9,
            requires_sudo: false,
            risk_level,
        }
    }

    fn analysis(data: HashMap<String, String>) -> ErrorAnalysis {
        ErrorAnalysis {
            matched_pattern: ErrorPattern {
                id: "test".to_string(),
                name: "test".to_string(),
                description: "test pattern".to_string(),
                category: ErrorCategory::Package,
                severity: ErrorSeverity::Low,
                patterns: Vec::new(),
                fix_strategy: FixStrategy::Custom("test".to_string()),
                success_rate: 0.9,
                platforms: Vec::new(),
                package_managers: Vec::new(),
            },
            confidence: 0.9,
            extracted_data: data,
            suggested_fixes: Vec::new(),
        }
    }

    #[test]
    fn build_tool_commands_are_native_and_manager_specific() {
        assert_eq!(
            build_tools_command("apt").unwrap(),
            ("apt-get", &["install", "-y", "build-essential"][..])
        );
        assert_eq!(
            build_tools_command("dnf").unwrap(),
            ("dnf", &["-y", "group", "install", "Development Tools"][..])
        );
        assert_eq!(
            build_tools_command("yum").unwrap(),
            ("yum", &["-y", "groupinstall", "Development Tools"][..])
        );
        assert_eq!(
            build_tools_command("pacman").unwrap(),
            (
                "pacman",
                &["-S", "--needed", "--noconfirm", "base-devel"][..]
            )
        );
        assert!(build_tools_command("unknown").is_err());
    }

    #[test]
    fn cleanup_commands_only_target_native_package_caches() {
        assert_eq!(cleanup_command("apt").unwrap(), ("apt-get", &["clean"][..]));
        assert_eq!(
            cleanup_command("dnf").unwrap(),
            ("dnf", &["clean", "packages"][..])
        );
        assert_eq!(
            cleanup_command("pacman").unwrap(),
            ("pacman", &["-Sc", "--noconfirm"][..])
        );
        assert!(cleanup_command("winget").is_err());
    }

    #[test]
    fn prepared_commands_substitute_arguments_and_reject_shell_operators() {
        let mut data = HashMap::new();
        data.insert("package".to_string(), "safe-package".to_string());
        let args = vec![
            "apt-get".to_string(),
            "install".to_string(),
            "{package}".to_string(),
        ];
        let prepared = prepare_command_args(&args, &data, |template, values| {
            let mut output = template.to_string();
            for (key, value) in values {
                output = output.replace(&format!("{{{key}}}"), value);
            }
            output
        })
        .unwrap();
        assert_eq!(prepared, ["apt-get", "install", "safe-package"]);

        let shell_args = vec!["echo".to_string(), "|".to_string(), "tee".to_string()];
        let unchanged = |template: &str, _values: &HashMap<String, String>| template.to_string();
        assert!(prepare_command_args(&shell_args, &data, unchanged).is_err());
        assert!(
            prepare_command_args(&[], &data, unchanged)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn package_identifiers_reject_options_and_shell_text() {
        assert!(safe_package_identifier("libfoo1"));
        assert!(!safe_package_identifier("--help"));
        assert!(!safe_package_identifier("libfoo; rm -rf /"));
        assert!(!safe_package_identifier(""));
    }

    #[test]
    fn clean_retry_never_claims_an_unrun_retry_succeeded() {
        assert!(!finish_clean_retry(0, false).unwrap());
        assert!(finish_clean_retry(2, false).unwrap());
        assert!(finish_clean_retry(1, true).is_err());
    }

    #[tokio::test]
    async fn unsupported_automatic_retries_return_actionable_errors() {
        let fixer = ErrorFixer::new(Output::new("never".to_string(), false), false, false);
        let data = HashMap::new();

        let sudo_error = fixer
            .execute_builtin("retry_with_sudo", &data)
            .await
            .expect_err("sudo retry has no original command context");
        assert!(sudo_error.to_string().contains("Rerun it explicitly"));

        let timeout_error = fixer
            .execute_builtin("retry_with_timeout", &data)
            .await
            .expect_err("timeout retry has no original command context");
        assert!(timeout_error.to_string().contains("longer timeout"));
    }

    #[tokio::test]
    async fn repository_404_fix_does_not_claim_metadata_refresh_is_a_repair() {
        let fixer = fixer(false, false);
        let error = fixer
            .fix_404_repositories()
            .await
            .expect_err("an obsolete source cannot be repaired without release information");

        assert!(error.to_string().contains("pkmgr repos list"));
    }

    #[test]
    fn auto_fix_policy_accepts_only_safe_and_low_risk_actions() {
        let fixer = fixer(false, true);
        for (risk, expected) in [
            (RiskLevel::Safe, true),
            (RiskLevel::Low, true),
            (RiskLevel::Medium, false),
            (RiskLevel::High, false),
        ] {
            let fix = suggestion(FixStrategy::Custom("plan".to_string()), risk);
            assert_eq!(fixer.should_apply_fix(&fix).expect("risk policy"), expected);
        }
    }

    #[tokio::test]
    async fn dry_run_displays_safe_strategy_without_executing_it() {
        let fixer = fixer(true, true);
        let fix = suggestion(
            FixStrategy::CommandSequence(vec![vec!["true".to_string()], vec!["false".to_string()]]),
            RiskLevel::Safe,
        );

        assert!(
            !fixer
                .apply_fix(&analysis(HashMap::new()), &fix)
                .await
                .expect("dry run result")
        );
    }

    #[tokio::test]
    async fn command_and_sequence_strategies_report_process_success_and_failure() {
        let fixer = fixer(false, true);
        let data = HashMap::new();

        assert!(
            fixer
                .execute_strategy(&FixStrategy::Command(vec!["true".to_string()]), &data)
                .await
                .expect("successful command")
        );
        assert!(
            !fixer
                .execute_strategy(&FixStrategy::Command(vec!["false".to_string()]), &data)
                .await
                .expect("failed command")
        );
        assert!(
            !fixer
                .execute_strategy(
                    &FixStrategy::CommandSequence(vec![
                        vec!["true".to_string()],
                        vec!["false".to_string()],
                        vec!["true".to_string()],
                    ]),
                    &data,
                )
                .await
                .expect("sequence stops at first failed command")
        );
        assert!(
            fixer
                .execute_strategy(
                    &FixStrategy::CommandSequence(vec![vec!["true".to_string()]]),
                    &data,
                )
                .await
                .expect("successful sequence")
        );
    }

    #[tokio::test]
    async fn unsupported_strategy_paths_fail_without_running_system_changes() {
        let fixer = fixer(false, true);
        let data = HashMap::new();
        let strategies = [
            FixStrategy::Rebuild {
                package: "demo".to_string(),
            },
            FixStrategy::ForceOverwrite {
                patterns: vec!["/etc/example".to_string()],
            },
            FixStrategy::UpdateComponent {
                component: "unknown".to_string(),
            },
            FixStrategy::Reconfigure {
                service: "bad;name".to_string(),
            },
            FixStrategy::Custom("unregistered".to_string()),
        ];
        for strategy in strategies {
            assert!(fixer.execute_strategy(&strategy, &data).await.is_err());
        }
        assert!(
            !fixer
                .fix_environment(&HashMap::new(), false)
                .expect("empty environment fix is a no-op")
        );
        assert!(
            fixer
                .fix_environment(
                    &HashMap::from([("KEY".to_string(), "value".to_string())]),
                    true
                )
                .is_err()
        );
        assert!(fixer.execute_builtin("unknown", &data).await.is_err());
        assert!(
            fixer
                .execute_builtin("find_and_install_library", &data)
                .await
                .is_err()
        );
        assert!(fixer.find_and_install_library("bad;name").await.is_err());
        assert!(fixer.clear_package_locks().await.is_err());
        assert!(fixer.install_build_tools().await.is_err());
        assert!(fixer.cleanup_disk_space().await.is_err());
        assert!(fixer.update_component("keyring").await.is_err());
        assert!(fixer.reconfigure_service("valid-package").await.is_err());
        assert!(
            !fixer
                .execute_builtin(
                    "suggest_env_var",
                    &HashMap::from([("variable".to_string(), "APP_MODE".to_string())]),
                )
                .await
                .expect("environment suggestion only reports guidance")
        );
        assert!(
            !fixer
                .execute_builtin(
                    "switch_python_version",
                    &HashMap::from([("version".to_string(), "3.12".to_string())]),
                )
                .await
                .expect("Python version guidance")
        );
        assert!(
            !fixer
                .execute_builtin(
                    "switch_node_version",
                    &HashMap::from([("version".to_string(), "20".to_string())]),
                )
                .await
                .expect("Node version guidance")
        );
        assert!(
            fixer
                .execute_strategy(
                    &FixStrategy::CleanRetry {
                        clean_commands: Vec::new(),
                        retry_original: true,
                    },
                    &data,
                )
                .await
                .is_err()
        );
    }
}
