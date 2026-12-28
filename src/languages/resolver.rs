use crate::core::config::Config;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::env;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

/// Version resolution priority levels
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum VersionSource {
    CommandLineOverride,
    CurrentDirectoryFile,
    ParentDirectoryFile,
    ProjectManifest,
    UserDefault,
    SystemDefault,
    SystemInstalled,
}

/// Resolved version information
#[derive(Debug, Clone)]
pub struct ResolvedVersion {
    pub version: String,
    pub source: VersionSource,
    pub path: PathBuf,
    pub description: String,
}

/// Language version resolver
pub struct VersionResolver {
    language: String,
}

impl VersionResolver {
    pub fn new(language: String) -> Self {
        Self { language }
    }

    /// Resolve version using priority order from CLAUDE.md specification
    pub async fn resolve_version(
        &self,
        override_version: Option<String>,
    ) -> Result<ResolvedVersion> {
        // 1. Command line override (--version flag)
        if let Some(version) = override_version {
            if let Some(resolved) = self.find_installed_version(&version).await? {
                return Ok(ResolvedVersion {
                    version: version.clone(),
                    source: VersionSource::CommandLineOverride,
                    path: resolved,
                    description: format!("Command line override: {}", version),
                });
            } else {
                bail!(
                    "Specified version {} not found for {}",
                    version,
                    self.language
                );
            }
        }

        // 2. Current directory version file
        if let Some(version) = self.check_current_directory_version()?
            && let Some(resolved) = self.find_installed_version(&version).await?
        {
            return Ok(ResolvedVersion {
                version: version.clone(),
                source: VersionSource::CurrentDirectoryFile,
                path: resolved,
                description: format!("Current directory version file: {}", version),
            });
        }

        // 3. Parent directory search (up to VCS root or 5 levels)
        if let Some((version, level)) = self.search_parent_directories()?
            && let Some(resolved) = self.find_installed_version(&version).await?
        {
            return Ok(ResolvedVersion {
                version: version.clone(),
                source: VersionSource::ParentDirectoryFile,
                path: resolved,
                description: format!("Parent directory (level {}): {}", level, version),
            });
        }

        // 4. Project manifest file
        if let Some(version) = self.check_project_manifest()?
            && let Some(resolved) = self.find_installed_version(&version).await?
        {
            return Ok(ResolvedVersion {
                version: version.clone(),
                source: VersionSource::ProjectManifest,
                path: resolved,
                description: format!("Project manifest: {}", version),
            });
        }

        // 5. User default
        if let Some(version) = self.get_user_default()?
            && let Some(resolved) = self.find_installed_version(&version).await?
        {
            return Ok(ResolvedVersion {
                version: version.clone(),
                source: VersionSource::UserDefault,
                path: resolved,
                description: format!("User default: {}", version),
            });
        }

        // 6. System default
        if let Some(version) = self.get_system_default()?
            && let Some(resolved) = self.find_installed_version(&version).await?
        {
            return Ok(ResolvedVersion {
                version: version.clone(),
                source: VersionSource::SystemDefault,
                path: resolved,
                description: format!("System default: {}", version),
            });
        }

        // 7. System installed version
        if let Some(resolved) = self.find_system_version().await? {
            return Ok(ResolvedVersion {
                version: "system".to_string(),
                source: VersionSource::SystemInstalled,
                path: resolved,
                description: "System installed version".to_string(),
            });
        }

        // 8. Prompt to install if TTY, error if non-interactive
        if std::io::stdout().is_terminal() {
            bail!(
                "{} not found. Run 'pkmgr {} install <version>' to install a version",
                self.language,
                self.language
            );
        } else {
            bail!(
                "{} not found and running in non-interactive mode",
                self.language
            );
        }
    }

    /// Check for version files in current directory
    fn check_current_directory_version(&self) -> Result<Option<String>> {
        let current_dir = env::current_dir()?;
        self.check_version_file_in_dir(&current_dir)
    }

    /// Search parent directories up to VCS root or 5 levels
    fn search_parent_directories(&self) -> Result<Option<(String, usize)>> {
        let mut current_dir = env::current_dir()?;
        let mut level = 0;

        while level < 5 {
            // Move to parent directory
            if let Some(parent) = current_dir.parent() {
                current_dir = parent.to_path_buf();
                level += 1;

                // Check if this is a VCS root
                if self.is_vcs_root(&current_dir) {
                    // Check for version file in VCS root and stop
                    if let Some(version) = self.check_version_file_in_dir(&current_dir)? {
                        return Ok(Some((version, level)));
                    }
                    break;
                }

                // Check for version file in this directory
                if let Some(version) = self.check_version_file_in_dir(&current_dir)? {
                    return Ok(Some((version, level)));
                }
            } else {
                break; // Reached filesystem root
            }
        }

        Ok(None)
    }

    /// Check if directory is a VCS root
    fn is_vcs_root(&self, dir: &Path) -> bool {
        dir.join(".git").exists()
            || dir.join(".hg").exists()
            || dir.join(".svn").exists()
            || dir.join(".bzr").exists()
    }

    /// Check for version file in a specific directory
    fn check_version_file_in_dir(&self, dir: &Path) -> Result<Option<String>> {
        let version_files = self.get_version_file_names();

        for file_name in version_files {
            let file_path = dir.join(file_name);
            if file_path.exists() {
                let content =
                    fs::read_to_string(file_path).context(crate::common::i18n::text_with(
                        "domain.languages.resolver.read_file_failed",
                        &[("file", file_name)],
                    ))?;
                let version = content.trim().to_string();
                if !version.is_empty() {
                    return Ok(Some(version));
                }
            }
        }

        Ok(None)
    }

    /// Get version file names for the language
    fn get_version_file_names(&self) -> Vec<&str> {
        match self.language.as_str() {
            "python" => vec![".python-version"],
            "node" => vec![".nvmrc", ".node-version"],
            "ruby" => vec![".ruby-version"],
            "go" => vec![".go-version"],
            "rust" => vec!["rust-toolchain.toml", "rust-toolchain"],
            "php" => vec![".php-version"],
            "java" => vec![".java-version"],
            "dotnet" => vec!["global.json"],
            "perl" => vec![".perl-version"],
            "lua" => vec![".lua-version"],
            _ => vec![],
        }
    }

    /// Check project manifest files for version requirements
    fn check_project_manifest(&self) -> Result<Option<String>> {
        let current_dir = env::current_dir()?;

        match self.language.as_str() {
            "node" => self.check_package_json(&current_dir),
            "python" => self.check_python_manifest(&current_dir),
            "ruby" => self.check_gemfile(&current_dir),
            "go" => self.check_go_mod(&current_dir),
            "dotnet" => self.check_csproj(&current_dir),
            _ => Ok(None),
        }
    }

    /// Check package.json engines.node field
    fn check_package_json(&self, dir: &Path) -> Result<Option<String>> {
        let package_json = dir.join("package.json");
        if package_json.exists() {
            let content = fs::read_to_string(package_json)?;
            let json: Value = serde_json::from_str(&content)?;

            if let Some(engines) = json.get("engines")
                && let Some(node_version) = engines.get("node")
                && let Some(version_str) = node_version.as_str()
            {
                // Extract version from range like ">=14.0.0" or "^16.0.0"
                return Ok(Some(self.extract_version_from_range(version_str)));
            }
        }
        Ok(None)
    }

    /// Check Python manifest files (pyproject.toml, setup.py, requirements.txt)
    fn check_python_manifest(&self, dir: &Path) -> Result<Option<String>> {
        // Check pyproject.toml
        let pyproject = dir.join("pyproject.toml");
        if pyproject.exists() {
            let content = fs::read_to_string(pyproject)?;
            // Basic TOML parsing for python_requires
            for line in content.lines() {
                if line.trim().starts_with("python_requires")
                    && let Some(version) = self.extract_python_version_from_line(line)
                {
                    return Ok(Some(version));
                }
            }
        }

        // Could also check setup.py and requirements.txt here
        Ok(None)
    }

    /// Extract version from requirement ranges
    fn extract_version_from_range(&self, range: &str) -> String {
        // Simple extraction - remove operators and get major.minor
        let cleaned = range.trim_start_matches(&['>', '<', '=', '^', '~'][..]);
        if let Some(dot_pos) = cleaned.find('.') {
            if let Some(second_dot) = cleaned[dot_pos + 1..].find('.') {
                // Return major.minor from major.minor.patch
                cleaned[..dot_pos + 1 + second_dot].to_string()
            } else {
                // Already major.minor
                cleaned.to_string()
            }
        } else {
            // Just major version, append .0
            format!("{}.0", cleaned)
        }
    }

    /// Extract Python version from pyproject.toml line
    fn extract_python_version_from_line(&self, line: &str) -> Option<String> {
        // Look for patterns like 'python_requires = ">=3.8"'
        if let Some(start) = line.find('"')
            && let Some(end) = line.rfind('"')
        {
            let version_spec = &line[start + 1..end];
            return Some(self.extract_version_from_range(version_spec));
        }
        None
    }

    /// Check a Ruby Gemfile for a declared runtime version.
    fn check_gemfile(&self, dir: &Path) -> Result<Option<String>> {
        let path = dir.join("Gemfile");
        let Some(content) = read_optional_manifest(&path)? else {
            return Ok(None);
        };

        for line in content.lines() {
            let line = line.split('#').next().unwrap_or_default().trim();
            let Some(rest) = line.strip_prefix("ruby") else {
                continue;
            };
            if !rest.starts_with(char::is_whitespace) {
                continue;
            }
            if let Some(version) =
                quoted_value(rest).and_then(|value| self.version_from_requirement(value))
            {
                return Ok(Some(version));
            }
        }
        Ok(None)
    }

    /// Check go.mod for the toolchain or language version declared by the project.
    fn check_go_mod(&self, dir: &Path) -> Result<Option<String>> {
        let path = dir.join("go.mod");
        let Some(content) = read_optional_manifest(&path)? else {
            return Ok(None);
        };
        let mut language_version = None;
        for line in content.lines() {
            let line = line.split("//").next().unwrap_or_default().trim();
            let mut fields = line.split_whitespace();
            match fields.next() {
                Some("toolchain") => {
                    if let Some(version) = fields.next().and_then(parse_go_version) {
                        return Ok(Some(version));
                    }
                }
                Some("go") => {
                    language_version = fields.next().and_then(parse_go_version);
                }
                _ => {}
            }
        }
        Ok(language_version)
    }

    /// Check an MSBuild project for a concrete .NET target framework version.
    fn check_csproj(&self, dir: &Path) -> Result<Option<String>> {
        let mut projects = fs::read_dir(dir)
            .with_context(|| {
                crate::common::i18n::text_with(
                    "domain.languages.resolver.read_project_directory",
                    &[("path", &dir.display().to_string())],
                )
            })?
            .filter_map(std::result::Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "csproj"))
            .collect::<Vec<_>>();
        projects.sort();

        for path in projects {
            let content = fs::read_to_string(&path).with_context(|| {
                crate::common::i18n::text_with(
                    "domain.languages.resolver.read_dotnet_project",
                    &[("path", &path.display().to_string())],
                )
            })?;
            if let Some(version) = find_target_framework(&content) {
                return Ok(Some(version));
            }
        }
        Ok(None)
    }

    fn version_from_requirement(&self, requirement: &str) -> Option<String> {
        let digits = requirement.find(|character: char| character.is_ascii_digit())?;
        let version = requirement[digits..]
            .chars()
            .take_while(|character| character.is_ascii_digit() || *character == '.')
            .collect::<String>();
        let mut components = version.split('.');
        let major = components.next()?;
        let minor = components.next()?;
        if major.is_empty() || minor.is_empty() || !major.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        Some(format!("{major}.{minor}"))
    }

    /// Get user default version
    fn get_user_default(&self) -> Result<Option<String>> {
        let current_file = Config::default_data_dir()?
            .join("languages")
            .join(&self.language)
            .join("current");

        if current_file.exists() {
            let version = fs::read_to_string(current_file)?.trim().to_string();
            if !version.is_empty() {
                return Ok(Some(version));
            }
        }

        Ok(None)
    }

    /// Get system default version
    fn get_system_default(&self) -> Result<Option<String>> {
        let current_file = PathBuf::from("/usr/local/share")
            .join(crate::core::build_info::INTERNAL_ORG)
            .join(crate::core::build_info::INTERNAL_NAME)
            .join("languages")
            .join(&self.language)
            .join("current");

        if current_file.exists() {
            let version = fs::read_to_string(current_file)?.trim().to_string();
            if !version.is_empty() {
                return Ok(Some(version));
            }
        }

        Ok(None)
    }

    /// Find installed version in pkmgr-managed locations
    async fn find_installed_version(&self, version: &str) -> Result<Option<PathBuf>> {
        // Check user installation first
        if dirs::home_dir().is_some() {
            let user_path = Config::default_data_dir()?
                .join("languages")
                .join(&self.language)
                .join(version);

            if let Some(runtime_path) = self.managed_runtime_path(&user_path) {
                return Ok(Some(runtime_path));
            }
        }

        // Check system installation
        let system_path = PathBuf::from("/usr/local/share")
            .join(crate::core::build_info::INTERNAL_ORG)
            .join(crate::core::build_info::INTERNAL_NAME)
            .join("languages")
            .join(&self.language)
            .join(version);

        if let Some(runtime_path) = self.managed_runtime_path(&system_path) {
            return Ok(Some(runtime_path));
        }

        Ok(None)
    }

    fn managed_runtime_path(&self, record_dir: &Path) -> Option<PathBuf> {
        if !record_dir.exists() {
            return None;
        }
        let binary_name = self.get_primary_binary_name();
        let record = record_dir.join(".pkmgr-runtime-path");
        let runtime_path = if record.is_file() {
            let path = PathBuf::from(fs::read_to_string(record).ok()?.trim());
            let plugin_root = record_dir
                .parent()?
                .parent()?
                .join("mise-data")
                .join("installs")
                .join(self.mise_plugin_name());
            if !path.starts_with(plugin_root) {
                return None;
            }
            path
        } else {
            record_dir.to_path_buf()
        };
        let binary_path = runtime_path.join("bin").join(binary_name);
        let root_binary = runtime_path.join(binary_name);
        if binary_path.is_file() || (self.language == "dotnet" && root_binary.is_file()) {
            Some(runtime_path)
        } else {
            None
        }
    }

    fn mise_plugin_name(&self) -> &str {
        match self.language.as_str() {
            "python" => "python",
            "node" => "node",
            "go" => "go",
            "rust" => "rust",
            "ruby" => "ruby",
            "php" => "php",
            "java" => "java",
            "dotnet" => "dotnet",
            "perl" => "perl",
            "lua" => "lua",
            _ => &self.language,
        }
    }

    /// Find system-installed version
    async fn find_system_version(&self) -> Result<Option<PathBuf>> {
        let binary_name = self.get_primary_binary_name();

        if let Ok(system_path) = which::which(binary_name) {
            return Ok(Some(system_path));
        }

        Ok(None)
    }

    /// Get primary binary name for the language
    fn get_primary_binary_name(&self) -> &str {
        match self.language.as_str() {
            "python" => "python3",
            "node" => "node",
            "ruby" => "ruby",
            "rust" => "rustc",
            "go" => "go",
            "php" => "php",
            "java" => "java",
            "dotnet" => "dotnet",
            "perl" => "perl",
            "lua" => "lua",
            _ => &self.language,
        }
    }
}

fn read_optional_manifest(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| {
            crate::common::i18n::text_with(
                "domain.languages.resolver.read_manifest",
                &[("path", &path.display().to_string())],
            )
        }),
    }
}

fn quoted_value(input: &str) -> Option<&str> {
    let quote = input.find(['\'', '"'])?;
    let delimiter = input.as_bytes()[quote] as char;
    let value_start = quote + 1;
    let value_end = input[value_start..].find(delimiter)? + value_start;
    Some(&input[value_start..value_end])
}

fn parse_go_version(value: &str) -> Option<String> {
    let value = value.strip_prefix("go").unwrap_or(value);
    let mut components = value.split('.');
    let major = components.next()?;
    let minor = components.next()?;
    if major.is_empty()
        || minor.is_empty()
        || !major.chars().all(|character| character.is_ascii_digit())
        || !minor.chars().all(|character| character.is_ascii_digit())
    {
        return None;
    }
    let patch = components.next();
    if components.next().is_some()
        || patch.is_some_and(|part| part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some(match patch {
        Some(patch) => format!("{major}.{minor}.{patch}"),
        None => format!("{major}.{minor}"),
    })
}

fn find_target_framework(project: &str) -> Option<String> {
    for tag in ["TargetFramework", "TargetFrameworks"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let Some(start) = project.find(&open).map(|index| index + open.len()) else {
            continue;
        };
        let Some(end) = project[start..].find(&close).map(|index| index + start) else {
            continue;
        };
        for framework in project[start..end].split(';') {
            if let Some(version) = parse_target_framework(framework.trim()) {
                return Some(version);
            }
        }
    }
    None
}

fn parse_target_framework(framework: &str) -> Option<String> {
    let version = framework
        .strip_prefix("netcoreapp")
        .or_else(|| framework.strip_prefix("net"))?;
    let version = version.trim_start_matches('v');
    let version = version.split('-').next()?;
    let mut components = version.split('.');
    let major = components.next()?;
    if major.is_empty() || !major.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    let minor = components.next();
    if minor.is_some_and(|part| part.is_empty() || !part.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    Some(match minor {
        Some(minor) => format!("{major}.{minor}"),
        None => format!("{major}.0"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruby_manifest_extracts_a_concrete_version_and_ignores_comments() {
        let temp = crate::test_support::tempdir();
        fs::write(
            temp.path().join("Gemfile"),
            "# ruby '9.9'\nsource 'https://rubygems.org'\nruby '>= 3.2.4', engine: 'ruby'\n",
        )
        .expect("write Gemfile");
        let resolver = VersionResolver::new("ruby".to_string());
        assert_eq!(
            resolver.check_gemfile(temp.path()).unwrap(),
            Some("3.2".into())
        );
    }

    #[test]
    fn ruby_manifest_without_runtime_declaration_returns_none() {
        let temp = crate::test_support::tempdir();
        fs::write(
            temp.path().join("Gemfile"),
            "source 'https://rubygems.org'\n",
        )
        .expect("write Gemfile");
        let resolver = VersionResolver::new("ruby".to_string());
        assert_eq!(resolver.check_gemfile(temp.path()).unwrap(), None);
    }

    #[test]
    fn go_manifest_prefers_explicit_toolchain_and_validates_versions() {
        let temp = crate::test_support::tempdir();
        fs::write(
            temp.path().join("go.mod"),
            "module example.invalid/app\ngo 1.22\ntoolchain go1.23.4\n",
        )
        .expect("write go.mod");
        let resolver = VersionResolver::new("go".to_string());
        assert_eq!(
            resolver.check_go_mod(temp.path()).unwrap(),
            Some("1.23.4".into())
        );
        assert_eq!(parse_go_version("1.x"), None);
        assert_eq!(parse_go_version("go1.23"), Some("1.23".into()));
    }

    #[test]
    fn dotnet_project_extracts_first_supported_target_framework() {
        let temp = crate::test_support::tempdir();
        fs::write(
            temp.path().join("app.csproj"),
            "<Project><PropertyGroup><TargetFrameworks>netstandard2.1;net8.0;net9.0</TargetFrameworks></PropertyGroup></Project>",
        )
        .expect("write project");
        let resolver = VersionResolver::new("dotnet".to_string());
        assert_eq!(
            resolver.check_csproj(temp.path()).unwrap(),
            Some("8.0".into())
        );
        assert_eq!(parse_target_framework("netcoreapp3.1"), Some("3.1".into()));
        assert_eq!(parse_target_framework("netstandard2.1"), None);
    }

    #[test]
    fn missing_manifests_return_none() {
        let temp = crate::test_support::tempdir();
        let resolver = VersionResolver::new("go".to_string());
        assert_eq!(resolver.check_go_mod(temp.path()).unwrap(), None);
        assert_eq!(resolver.check_gemfile(temp.path()).unwrap(), None);
    }

    #[test]
    fn version_file_names_cover_each_supported_language() {
        for (language, expected) in [
            ("python", vec![".python-version"]),
            ("node", vec![".nvmrc", ".node-version"]),
            ("ruby", vec![".ruby-version"]),
            ("go", vec![".go-version"]),
            ("rust", vec!["rust-toolchain.toml", "rust-toolchain"]),
            ("php", vec![".php-version"]),
            ("java", vec![".java-version"]),
            ("dotnet", vec!["global.json"]),
            ("perl", vec![".perl-version"]),
            ("lua", vec![".lua-version"]),
            ("unknown", Vec::new()),
        ] {
            assert_eq!(
                VersionResolver::new(language.to_string()).get_version_file_names(),
                expected
            );
        }
    }

    #[test]
    fn version_file_search_uses_first_nonempty_file_and_trims_whitespace() {
        let temp = crate::test_support::tempdir();
        fs::write(temp.path().join(".nvmrc"), "  \n").expect("write empty version file");
        fs::write(temp.path().join(".node-version"), "  20.11.1  \n")
            .expect("write fallback version file");
        let resolver = VersionResolver::new("node".to_string());

        assert_eq!(
            resolver.check_version_file_in_dir(temp.path()).unwrap(),
            Some("20.11.1".to_string())
        );
        fs::write(temp.path().join(".nvmrc"), "18.19.0\n").expect("write first version");
        assert_eq!(
            resolver.check_version_file_in_dir(temp.path()).unwrap(),
            Some("18.19.0".to_string())
        );
    }

    #[test]
    fn node_and_python_manifests_extract_supported_runtime_ranges() {
        let temp = crate::test_support::tempdir();
        fs::write(
            temp.path().join("package.json"),
            r#"{"engines":{"node":">=20.11.1"}}"#,
        )
        .expect("write package manifest");
        let node = VersionResolver::new("node".to_string());
        assert_eq!(
            node.check_package_json(temp.path()).unwrap(),
            Some("20.11".to_string())
        );

        fs::write(
            temp.path().join("pyproject.toml"),
            "[project]\npython_requires = \"~=3.12.1\"\n",
        )
        .expect("write Python manifest");
        let python = VersionResolver::new("python".to_string());
        assert_eq!(
            python.check_python_manifest(temp.path()).unwrap(),
            Some("3.12".to_string())
        );
        assert_eq!(python.extract_version_from_range("17"), "17.0");
        assert_eq!(python.extract_version_from_range("3.8"), "3.8");
        assert_eq!(
            python.extract_python_version_from_line("python_requires = '>=3.9'"),
            None
        );
    }

    #[test]
    fn manifest_parsers_report_invalid_json_and_missing_project_directories() {
        let temp = crate::test_support::tempdir();
        fs::write(temp.path().join("package.json"), "{").expect("write malformed JSON");
        let node = VersionResolver::new("node".to_string());
        assert!(node.check_package_json(temp.path()).is_err());
        assert!(node.check_csproj(&temp.path().join("missing")).is_err());
        assert_eq!(find_target_framework("<Project></Project>"), None);
        assert_eq!(quoted_value("no quoted value"), None);
        assert_eq!(
            quoted_value("runtime '3.2' trailing \"value\""),
            Some("3.2")
        );
        assert_eq!(parse_target_framework("netv8"), Some("8.0".to_string()));
        assert_eq!(parse_target_framework("netx.1"), None);
        assert_eq!(parse_go_version("1.20.1.2"), None);
    }
}
