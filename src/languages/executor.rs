use crate::languages::resolver::{ResolvedVersion, VersionResolver};
use crate::ui::output::Output;
#[cfg(not(unix))]
use anyhow::Context;
use anyhow::{Result, bail};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

/// Language command executor
pub struct LanguageExecutor {
    language: String,
    command_name: String,
    output: Output,
}

impl LanguageExecutor {
    pub fn new(language: String, command_name: String, output: Output) -> Self {
        Self {
            language,
            command_name,
            output,
        }
    }

    /// Execute the language command with version resolution
    pub async fn execute(&self, args: Vec<String>) -> Result<()> {
        // Check if this is a version override request
        let override_version = self.extract_version_override(&args);

        // Resolve version
        let resolver = VersionResolver::new(self.language.clone());
        let resolved = resolver.resolve_version(override_version).await?;

        self.output.debug(&format!(
            "🎯 Resolved {} version: {} ({})",
            self.language, resolved.version, resolved.description
        ));

        // Set up environment variables
        let env_vars = self.setup_environment(&resolved)?;

        // Get the actual executable path
        let executable_path = self.get_executable_path(&resolved)?;

        // Filter out pkmgr-specific arguments
        let filtered_args = self.filter_arguments(args);

        self.output.debug(&format!(
            "🚀 Executing: {} with args: {:?}",
            executable_path.display(),
            filtered_args
        ));

        // Execute with execve() (replaces current process)
        let mut cmd = Command::new(&executable_path);
        cmd.args(&filtered_args);

        // Set environment variables
        for (key, value) in env_vars {
            cmd.env(key, value);
        }

        // On Unix, use exec to replace the current process
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            let error = cmd.exec();
            // If we reach here, exec failed
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.languages.execution_failed",
                    &[
                        ("path", &executable_path.display().to_string()),
                        ("details", &error.to_string())
                    ]
                )
            );
        }

        // On non-Unix platforms, run as child process
        #[cfg(not(unix))]
        {
            let status = cmd.status().context(crate::common::i18n::text(
                "domain.languages.executor.failed.to.execute.command",
            ))?;
            std::process::exit(status.code().unwrap_or(1));
        }
    }

    /// Extract version override from arguments (--version flag)
    fn extract_version_override(&self, args: &[String]) -> Option<String> {
        for (i, arg) in args.iter().enumerate() {
            if arg == "--version" && i + 1 < args.len() {
                return Some(args[i + 1].clone());
            }
        }
        None
    }

    /// Set up environment variables for the language
    fn setup_environment(&self, resolved: &ResolvedVersion) -> Result<HashMap<String, String>> {
        let mut env_vars = HashMap::new();

        match self.language.as_str() {
            "python" => self.setup_python_env(&mut env_vars, resolved)?,
            "node" => self.setup_node_env(&mut env_vars, resolved)?,
            "ruby" => self.setup_ruby_env(&mut env_vars, resolved)?,
            "rust" => self.setup_rust_env(&mut env_vars, resolved)?,
            "go" => self.setup_go_env(&mut env_vars, resolved)?,
            "php" => self.setup_php_env(&mut env_vars, resolved)?,
            "java" => self.setup_java_env(&mut env_vars, resolved)?,
            "dotnet" => self.setup_dotnet_env(&mut env_vars, resolved)?,
            _ => {}
        }

        Ok(env_vars)
    }

    /// Set up Python environment variables
    fn setup_python_env(
        &self,
        env_vars: &mut HashMap<String, String>,
        resolved: &ResolvedVersion,
    ) -> Result<()> {
        if resolved.version != "system" {
            let base_path = &resolved.path;

            // Extract major.minor from version for site-packages path
            let version_parts: Vec<&str> = resolved.version.split('.').collect();
            let major_minor = if version_parts.len() >= 2 {
                format!("{}.{}", version_parts[0], version_parts[1])
            } else {
                resolved.version.clone()
            };

            env_vars.insert(
                "PYTHONPATH".to_string(),
                format!(
                    "{}/lib/python{}/site-packages",
                    base_path.display(),
                    major_minor
                ),
            );
            env_vars.insert(
                "PYTHONUSERBASE".to_string(),
                base_path.display().to_string(),
            );
            env_vars.insert("PYTHONNOUSERSITE".to_string(), "1".to_string());
        }
        Ok(())
    }

    /// Set up Node.js environment variables
    fn setup_node_env(
        &self,
        env_vars: &mut HashMap<String, String>,
        resolved: &ResolvedVersion,
    ) -> Result<()> {
        if resolved.version != "system" {
            let base_path = &resolved.path;
            env_vars.insert(
                "NODE_PATH".to_string(),
                format!("{}/lib/node_modules", base_path.display()),
            );
            env_vars.insert(
                "NPM_CONFIG_PREFIX".to_string(),
                base_path.display().to_string(),
            );
            env_vars.insert(
                "NPM_CONFIG_USERCONFIG".to_string(),
                format!("{}/.npmrc", base_path.display()),
            );
        }
        Ok(())
    }

    /// Set up Ruby environment variables
    fn setup_ruby_env(
        &self,
        env_vars: &mut HashMap<String, String>,
        resolved: &ResolvedVersion,
    ) -> Result<()> {
        if resolved.version != "system" {
            let base_path = &resolved.path;
            env_vars.insert(
                "GEM_HOME".to_string(),
                format!("{}/lib/ruby/gems/{}", base_path.display(), resolved.version),
            );
            env_vars.insert(
                "GEM_PATH".to_string(),
                format!("{}/lib/ruby/gems/{}", base_path.display(), resolved.version),
            );
            env_vars.insert(
                "RUBYLIB".to_string(),
                format!("{}/lib/ruby/{}", base_path.display(), resolved.version),
            );
        }
        Ok(())
    }

    /// Set up Rust environment variables
    fn setup_rust_env(
        &self,
        env_vars: &mut HashMap<String, String>,
        resolved: &ResolvedVersion,
    ) -> Result<()> {
        if resolved.version != "system" {
            let base_path = &resolved.path;
            env_vars.insert("RUSTUP_HOME".to_string(), base_path.display().to_string());
            env_vars.insert("CARGO_HOME".to_string(), base_path.display().to_string());
            env_vars.insert(
                "RUSTC".to_string(),
                format!("{}/bin/rustc", base_path.display()),
            );
        }
        Ok(())
    }

    /// Set up Go environment variables
    fn setup_go_env(
        &self,
        env_vars: &mut HashMap<String, String>,
        resolved: &ResolvedVersion,
    ) -> Result<()> {
        if resolved.version != "system" {
            let base_path = &resolved.path;
            env_vars.insert("GOROOT".to_string(), base_path.display().to_string());

            // Set GOPATH to user's go directory
            if let Some(home) = dirs::home_dir() {
                env_vars.insert("GOPATH".to_string(), home.join("go").display().to_string());
            }

            env_vars.insert("GOBIN".to_string(), format!("{}/bin", base_path.display()));
            env_vars.insert("GO111MODULE".to_string(), "on".to_string());
        }
        Ok(())
    }

    /// Set up PHP environment variables
    fn setup_php_env(
        &self,
        env_vars: &mut HashMap<String, String>,
        resolved: &ResolvedVersion,
    ) -> Result<()> {
        if resolved.version != "system" {
            let base_path = &resolved.path;
            env_vars.insert(
                "PHP_INI_DIR".to_string(),
                format!("{}/etc", base_path.display()),
            );
            env_vars.insert(
                "COMPOSER_HOME".to_string(),
                format!("{}/.composer", base_path.display()),
            );
        }
        Ok(())
    }

    /// Set up Java environment variables
    fn setup_java_env(
        &self,
        env_vars: &mut HashMap<String, String>,
        resolved: &ResolvedVersion,
    ) -> Result<()> {
        if resolved.version != "system" {
            let base_path = &resolved.path;
            env_vars.insert("JAVA_HOME".to_string(), base_path.display().to_string());
            env_vars.insert(
                "JRE_HOME".to_string(),
                format!("{}/jre", base_path.display()),
            );
            env_vars.insert(
                "CLASSPATH".to_string(),
                format!("{}/lib", base_path.display()),
            );
        }
        Ok(())
    }

    /// Set up .NET environment variables
    fn setup_dotnet_env(
        &self,
        env_vars: &mut HashMap<String, String>,
        resolved: &ResolvedVersion,
    ) -> Result<()> {
        if resolved.version != "system" {
            let base_path = &resolved.path;
            env_vars.insert("DOTNET_ROOT".to_string(), base_path.display().to_string());
            env_vars.insert(
                "DOTNET_CLI_HOME".to_string(),
                base_path.display().to_string(),
            );
            env_vars.insert(
                "DOTNET_TOOLS_PATH".to_string(),
                format!("{}/tools", base_path.display()),
            );
        }
        Ok(())
    }

    /// Get the actual executable path for the command
    fn get_executable_path(&self, resolved: &ResolvedVersion) -> Result<PathBuf> {
        if resolved.version == "system" {
            // For system version, use the resolved path directly
            return Ok(resolved.path.clone());
        }

        // For pkmgr-managed versions, construct the binary path
        let binary_name = self.map_command_to_binary();
        let executable_path = resolved.path.join("bin").join(binary_name);
        let root_executable = resolved.path.join(binary_name);
        let executable_path = if executable_path.is_file() {
            executable_path
        } else if self.language == "dotnet" && root_executable.is_file() {
            root_executable
        } else {
            bail!(
                "Executable not found in managed runtime {}",
                resolved.path.display()
            );
        };

        Ok(executable_path)
    }

    /// Map the called command name to the actual binary name
    fn map_command_to_binary(&self) -> &str {
        match self.command_name.as_str() {
            // Python commands
            "python" | "python3" => "python3",
            "pip" | "pip3" => "pip3",

            // Node.js commands
            "node" => "node",
            "npm" => "npm",
            "npx" => "npx",
            "yarn" => "yarn",

            // Ruby commands
            "ruby" => "ruby",
            "gem" => "gem",
            "bundle" => "bundle",
            "irb" => "irb",

            // Rust commands
            "cargo" => "cargo",
            "rustc" => "rustc",
            "rustup" => "rustup",

            // Go commands
            "go" => "go",
            "gofmt" => "gofmt",

            // Java commands
            "java" => "java",
            "javac" => "javac",
            "jar" => "jar",

            // .NET commands
            "dotnet" => "dotnet",

            // PHP commands
            "php" => "php",
            "composer" => "composer",

            // Default to the command name itself
            _ => &self.command_name,
        }
    }

    /// Filter out pkmgr-specific arguments
    fn filter_arguments(&self, args: Vec<String>) -> Vec<String> {
        let mut filtered = Vec::new();
        let mut skip_next = false;

        for arg in args.into_iter().skip(1) {
            // Skip argv[0] (program name)
            if skip_next {
                skip_next = false;
                continue;
            }

            // Skip pkmgr-specific arguments
            match arg.as_str() {
                "--version" => {
                    skip_next = true; // Skip the version value too
                    continue;
                }
                _ => filtered.push(arg),
            }
        }

        filtered
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages::resolver::VersionSource;

    fn executor(language: &str, command: &str) -> LanguageExecutor {
        LanguageExecutor::new(
            language.to_string(),
            command.to_string(),
            Output::new("never".to_string(), false),
        )
    }

    fn resolved(version: &str, path: PathBuf) -> ResolvedVersion {
        ResolvedVersion {
            version: version.to_string(),
            source: VersionSource::SystemInstalled,
            path,
            description: "test version".to_string(),
        }
    }

    #[test]
    fn version_override_requires_a_following_value() {
        let executor = executor("python", "python");
        assert_eq!(
            executor.extract_version_override(&[
                "python".to_string(),
                "--version".to_string(),
                "3.12.1".to_string(),
            ]),
            Some("3.12.1".to_string())
        );
        assert_eq!(
            executor.extract_version_override(&["python".to_string(), "--version".to_string()]),
            None
        );
        assert_eq!(executor.extract_version_override(&[]), None);
    }

    #[test]
    fn managed_language_environments_set_runtime_specific_variables() {
        let root = PathBuf::from("/opt/pkmgr/versions/3.12.1");
        let cases: &[(&str, &[(&str, &str)])] = &[
            (
                "python",
                &[
                    (
                        "PYTHONPATH",
                        "/opt/pkmgr/versions/3.12.1/lib/python3.12/site-packages",
                    ),
                    ("PYTHONUSERBASE", "/opt/pkmgr/versions/3.12.1"),
                    ("PYTHONNOUSERSITE", "1"),
                ],
            ),
            (
                "node",
                &[
                    ("NODE_PATH", "/opt/pkmgr/versions/3.12.1/lib/node_modules"),
                    ("NPM_CONFIG_PREFIX", "/opt/pkmgr/versions/3.12.1"),
                    ("NPM_CONFIG_USERCONFIG", "/opt/pkmgr/versions/3.12.1/.npmrc"),
                ],
            ),
            (
                "ruby",
                &[
                    (
                        "GEM_HOME",
                        "/opt/pkmgr/versions/3.12.1/lib/ruby/gems/3.12.1",
                    ),
                    (
                        "GEM_PATH",
                        "/opt/pkmgr/versions/3.12.1/lib/ruby/gems/3.12.1",
                    ),
                    ("RUBYLIB", "/opt/pkmgr/versions/3.12.1/lib/ruby/3.12.1"),
                ],
            ),
            (
                "rust",
                &[
                    ("RUSTUP_HOME", "/opt/pkmgr/versions/3.12.1"),
                    ("CARGO_HOME", "/opt/pkmgr/versions/3.12.1"),
                    ("RUSTC", "/opt/pkmgr/versions/3.12.1/bin/rustc"),
                ],
            ),
            (
                "php",
                &[
                    ("PHP_INI_DIR", "/opt/pkmgr/versions/3.12.1/etc"),
                    ("COMPOSER_HOME", "/opt/pkmgr/versions/3.12.1/.composer"),
                ],
            ),
            (
                "java",
                &[
                    ("JAVA_HOME", "/opt/pkmgr/versions/3.12.1"),
                    ("JRE_HOME", "/opt/pkmgr/versions/3.12.1/jre"),
                    ("CLASSPATH", "/opt/pkmgr/versions/3.12.1/lib"),
                ],
            ),
            (
                "dotnet",
                &[
                    ("DOTNET_ROOT", "/opt/pkmgr/versions/3.12.1"),
                    ("DOTNET_CLI_HOME", "/opt/pkmgr/versions/3.12.1"),
                    ("DOTNET_TOOLS_PATH", "/opt/pkmgr/versions/3.12.1/tools"),
                ],
            ),
        ];
        for (language, expected) in cases {
            let environment = executor(language, "runtime")
                .setup_environment(&resolved("3.12.1", root.clone()))
                .expect("build managed environment");
            for (key, value) in *expected {
                assert_eq!(
                    environment.get(*key).map(String::as_str),
                    Some(*value),
                    "{language} {key}"
                );
            }
        }

        let go = executor("go", "go")
            .setup_environment(&resolved("1.22.0", root))
            .expect("build Go environment");
        assert_eq!(
            go.get("GOROOT").map(String::as_str),
            Some("/opt/pkmgr/versions/3.12.1")
        );
        assert_eq!(
            go.get("GOBIN").map(String::as_str),
            Some("/opt/pkmgr/versions/3.12.1/bin")
        );
        assert_eq!(go.get("GO111MODULE").map(String::as_str), Some("on"));
        assert!(go.contains_key("GOPATH"));
    }

    #[test]
    fn system_and_unknown_language_environments_do_not_override_user_settings() {
        for language in [
            "python", "node", "ruby", "rust", "go", "php", "java", "dotnet", "unknown",
        ] {
            let environment = executor(language, "runtime")
                .setup_environment(&resolved("system", PathBuf::from("/usr/bin/runtime")))
                .expect("build system environment");
            assert!(environment.is_empty(), "{language}");
        }
    }

    #[test]
    fn managed_executable_paths_require_the_expected_binary() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let managed = resolved("3.12.1", temp.path().to_path_buf());
        let path = temp.path().join("bin/python3");
        std::fs::create_dir_all(path.parent().expect("bin directory")).expect("create bin");
        std::fs::write(&path, "binary fixture").expect("create binary fixture");
        assert_eq!(
            executor("python", "python")
                .get_executable_path(&managed)
                .unwrap(),
            path
        );
        assert!(
            executor("python", "missing")
                .get_executable_path(&managed)
                .is_err()
        );

        let system = resolved("system", PathBuf::from("/usr/bin/python3"));
        assert_eq!(
            executor("python", "python")
                .get_executable_path(&system)
                .unwrap(),
            system.path
        );
    }

    #[test]
    fn command_names_map_to_runtime_binaries_and_unknown_names_pass_through() {
        for (command, expected) in [
            ("python", "python3"),
            ("python3", "python3"),
            ("pip", "pip3"),
            ("pip3", "pip3"),
            ("node", "node"),
            ("npm", "npm"),
            ("npx", "npx"),
            ("yarn", "yarn"),
            ("ruby", "ruby"),
            ("gem", "gem"),
            ("bundle", "bundle"),
            ("irb", "irb"),
            ("cargo", "cargo"),
            ("rustc", "rustc"),
            ("rustup", "rustup"),
            ("go", "go"),
            ("gofmt", "gofmt"),
            ("java", "java"),
            ("javac", "javac"),
            ("jar", "jar"),
            ("dotnet", "dotnet"),
            ("php", "php"),
            ("composer", "composer"),
            ("custom-runtime", "custom-runtime"),
        ] {
            assert_eq!(
                executor("unknown", command).map_command_to_binary(),
                expected
            );
        }
    }

    #[test]
    fn pkmgr_version_arguments_are_removed_without_dropping_other_arguments() {
        let filtered = executor("python", "python").filter_arguments(vec![
            "python".to_string(),
            "--version".to_string(),
            "3.12".to_string(),
            "-c".to_string(),
            "print('ok')".to_string(),
        ]);
        assert_eq!(filtered, ["-c", "print('ok')"]);
        assert_eq!(
            executor("python", "python").filter_arguments(vec!["python".to_string()]),
            Vec::<String>::new()
        );
    }
}
