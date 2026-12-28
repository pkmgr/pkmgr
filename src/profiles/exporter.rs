use super::Profile;
use crate::ui::output::Output;
use anyhow::{Context, Result, bail};
use serde_json;
use std::fs;
use std::path::Path;

pub struct ProfileExporter {
    output: Output,
}

impl ProfileExporter {
    pub fn new(output: Output) -> Self {
        Self { output }
    }

    /// Export a profile to a file
    pub fn export(
        &self,
        profile_name: &str,
        output_path: &Path,
        format: ExportFormat,
    ) -> Result<()> {
        let profile = Profile::load(profile_name)?;

        self.output.progress(&crate::common::i18n::text_with(
            "domain.profiles.exporter.exporting.profile.to",
            &[
                ("value0", profile_name),
                ("value1", &format!("{}", output_path.display())),
            ],
        ));

        match format {
            ExportFormat::Toml => self.export_toml(&profile, output_path)?,
            ExportFormat::Json => self.export_json(&profile, output_path)?,
            ExportFormat::Shell => self.export_shell(&profile, output_path)?,
            ExportFormat::Dockerfile => self.export_dockerfile(&profile, output_path)?,
        }
        set_export_permissions(output_path, matches!(format, ExportFormat::Shell))?;

        self.output.success(&crate::common::i18n::text_with(
            "domain.profiles.exporter.profile.exported.to",
            &[("value0", &format!("{}", output_path.display()))],
        ));

        Ok(())
    }

    /// Export as TOML
    fn export_toml(&self, profile: &Profile, output_path: &Path) -> Result<()> {
        let content = toml::to_string_pretty(profile).context(crate::common::i18n::text(
            "domain.profiles.exporter.failed.to.serialize.profile.to.toml",
        ))?;

        fs::write(output_path, content).context(crate::common::i18n::text(
            "domain.profiles.exporter.failed.to.write.toml.file",
        ))?;
        set_export_permissions(output_path, false)?;

        Ok(())
    }

    /// Export as JSON
    fn export_json(&self, profile: &Profile, output_path: &Path) -> Result<()> {
        let content = serde_json::to_string_pretty(profile).context(crate::common::i18n::text(
            "domain.profiles.exporter.failed.to.serialize.profile.to.json",
        ))?;

        fs::write(output_path, content).context(crate::common::i18n::text(
            "domain.profiles.exporter.failed.to.write.json.file",
        ))?;
        set_export_permissions(output_path, false)?;

        Ok(())
    }

    /// Export as shell script
    fn export_shell(&self, profile: &Profile, output_path: &Path) -> Result<()> {
        if profile.scripts.has_commands() {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.profiles.exporter.cannot.export.profile.shell.commands.pkmgr.does.not.exe"
                )
            );
        }

        let mut script = String::new();

        script.push_str("#!/bin/bash\n");
        for line in profile.name.lines() {
            script.push_str(&format!("# pkmgr profile: {line}\n"));
        }
        for line in profile.description.lines() {
            script.push_str(&format!("# {line}\n"));
        }
        script.push_str(&format!(
            "# Generated at: {}\n\n",
            jiff::Timestamp::now().strftime("%Y-%m-%d %H:%M:%S")
        ));

        script.push_str("set -e\n\n");

        // Environment variables
        if !profile.environment.is_empty() {
            script.push_str("# Environment variables\n");
            for (key, value) in &profile.environment {
                if !valid_environment_key(key) {
                    anyhow::bail!(
                        "{}",
                        crate::common::i18n::text(
                            "domain.profiles.exporter.invalid.environment.variable.name.in.profile.key"
                        )
                    );
                }
                script.push_str(&format!("export {key}={}\n", shell_quote(value)));
            }
            script.push('\n');
        }

        // Repositories
        if !profile.repositories.is_empty() {
            script.push_str("# Add repositories\n");
            for repo in &profile.repositories {
                script.push_str(&format!("pkmgr repos add {}\n", shell_quote(&repo.url)));
            }
            script.push('\n');
        }

        // System packages
        if !profile.packages.system.is_empty() {
            script.push_str("# Install system packages\n");
            script.push_str("pkmgr install");
            for pkg in &profile.packages.system {
                script.push_str(&format!(
                    " \\\n  {}",
                    shell_quote(&package_with_version(pkg))
                ));
            }
            script.push_str("\n\n");
        }

        // Language packages
        for (lang, packages) in &profile.packages.languages {
            if !packages.is_empty() {
                script.push_str(&format!("# Install {} packages\n", lang));
                for pkg in packages {
                    script.push_str(&format!(
                        "pkmgr {} install {}",
                        shell_quote(lang),
                        shell_quote(&package_with_version(pkg))
                    ));
                    script.push('\n');
                }
                script.push('\n');
            }
        }

        // Binary tools
        if !profile.packages.binaries.is_empty() {
            script.push_str("# Install binary tools\n");
            for bin in &profile.packages.binaries {
                let repository = bin.version.as_ref().map_or_else(
                    || bin.repository.clone(),
                    |version| format!("{}@{version}", bin.repository),
                );
                script.push_str(&format!(
                    "pkmgr binary install {}",
                    shell_quote(&repository)
                ));
                script.push('\n');
            }
            script.push('\n');
        }

        script.push_str("echo \"Profile installation complete!\"\n");

        fs::write(output_path, script).context(crate::common::i18n::text(
            "domain.profiles.exporter.failed.to.write.shell.script",
        ))?;

        // Make executable
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(output_path)?.permissions();
            perms.set_mode(0o700);
            fs::set_permissions(output_path, perms)?;
        }

        Ok(())
    }

    /// Export as Dockerfile
    fn export_dockerfile(&self, profile: &Profile, output_path: &Path) -> Result<()> {
        let mut dockerfile = String::new();

        for line in profile.name.lines() {
            dockerfile.push_str(&format!("# pkmgr profile: {line}\n"));
        }
        for line in profile.description.lines() {
            dockerfile.push_str(&format!("# {line}\n"));
        }
        dockerfile.push('\n');

        dockerfile.push_str("FROM ubuntu:22.04\n\n");

        // Install pkmgr
        dockerfile.push_str("# Install pkmgr\n");
        dockerfile.push_str("RUN apt-get update && apt-get install -y curl && \\\n");
        dockerfile.push_str("    curl -sSL https://github.com/pkmgr/pkmgr/releases/latest/download/pkmgr-linux-x86_64 -o /usr/local/bin/pkmgr && \\\n");
        dockerfile.push_str("    chmod +x /usr/local/bin/pkmgr\n\n");

        // Environment variables
        if !profile.environment.is_empty() {
            dockerfile.push_str("# Environment variables\n");
            for (key, value) in &profile.environment {
                if !valid_environment_key(key)
                    || value
                        .chars()
                        .any(|character| matches!(character, '\n' | '\r' | '\0'))
                {
                    anyhow::bail!(
                        "{}",
                        crate::common::i18n::text(
                            "domain.profiles.exporter.invalid.environment.value.in.profile.for.dockerfile.exp"
                        )
                    );
                }
                let value = value
                    .replace('\\', "\\\\")
                    .replace('$', "\\$")
                    .replace('"', "\\\"");
                dockerfile.push_str(&format!("ENV {key}=\"{value}\"\n"));
            }
            dockerfile.push('\n');
        }

        // Add repositories
        if !profile.repositories.is_empty() {
            dockerfile.push_str("# Add repositories\n");
            dockerfile.push_str("RUN");
            for (i, repo) in profile.repositories.iter().enumerate() {
                if i > 0 {
                    dockerfile.push_str(" && \\\n   ");
                } else {
                    dockerfile.push(' ');
                }
                dockerfile.push_str(&format!("pkmgr repos add {}", shell_quote(&repo.url)));
            }
            dockerfile.push_str("\n\n");
        }

        // Install packages
        if !profile.packages.system.is_empty() {
            dockerfile.push_str("# Install system packages\n");
            dockerfile.push_str("RUN pkmgr install -y");
            for pkg in &profile.packages.system {
                dockerfile.push_str(&format!(
                    " \\\n    {}",
                    shell_quote(&package_with_version(pkg))
                ));
            }
            dockerfile.push_str("\n\n");
        }

        // Install language packages
        for (lang, packages) in &profile.packages.languages {
            if !packages.is_empty() {
                dockerfile.push_str(&format!("# Install {} packages\n", lang));
                dockerfile.push_str("RUN");
                for (i, pkg) in packages.iter().enumerate() {
                    if i > 0 {
                        dockerfile.push_str(" && \\\n   ");
                    } else {
                        dockerfile.push(' ');
                    }
                    dockerfile.push_str(&format!(
                        "pkmgr {} install {}",
                        shell_quote(lang),
                        shell_quote(&package_with_version(pkg))
                    ));
                }
                dockerfile.push_str("\n\n");
            }
        }

        // Install binaries
        if !profile.packages.binaries.is_empty() {
            dockerfile.push_str("# Install binary tools\n");
            dockerfile.push_str("RUN");
            for (i, bin) in profile.packages.binaries.iter().enumerate() {
                if i > 0 {
                    dockerfile.push_str(" && \\\n   ");
                } else {
                    dockerfile.push(' ');
                }
                let repository = bin.version.as_ref().map_or_else(
                    || bin.repository.clone(),
                    |version| format!("{}@{version}", bin.repository),
                );
                dockerfile.push_str(&format!(
                    "pkmgr binary install {}",
                    shell_quote(&repository)
                ));
            }
            dockerfile.push_str("\n\n");
        }

        dockerfile.push_str("CMD [\"/bin/bash\"]\n");

        fs::write(output_path, dockerfile).context(crate::common::i18n::text(
            "domain.profiles.exporter.failed.to.write.dockerfile",
        ))?;
        set_export_permissions(output_path, false)?;

        Ok(())
    }
}

#[cfg(unix)]
fn set_export_permissions(path: &Path, executable: bool) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if executable { 0o700 } else { 0o600 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_export_permissions(_path: &Path, _executable: bool) -> Result<()> {
    Ok(())
}

fn valid_environment_key(key: &str) -> bool {
    let mut characters = key.chars();
    characters
        .next()
        .is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn package_with_version(package: &super::PackageSpec) -> String {
    package.version.as_ref().map_or_else(
        || package.name.clone(),
        |version| format!("{}@{version}", package.name),
    )
}

#[derive(Debug, Clone, Copy)]
pub enum ExportFormat {
    Toml,
    Json,
    Shell,
    Dockerfile,
}

impl std::str::FromStr for ExportFormat {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "toml" => Ok(ExportFormat::Toml),
            "json" => Ok(ExportFormat::Json),
            "shell" | "sh" | "bash" => Ok(ExportFormat::Shell),
            "dockerfile" | "docker" => Ok(ExportFormat::Dockerfile),
            _ => Err(anyhow::anyhow!(crate::common::i18n::text_with(
                "messages.unknown_export_format",
                &[("format", s)],
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{PackageSpec, ProfilePackages};
    use std::collections::HashMap;

    fn sample_profile() -> Profile {
        let mut profile = Profile::new("developer".to_string())
            .with_description("Rust development tools".to_string());
        profile.packages = ProfilePackages {
            system: vec![PackageSpec {
                name: "git".to_string(),
                version: Some("2.45".to_string()),
                source: Some("apt".to_string()),
                options: HashMap::new(),
            }],
            ..ProfilePackages::default()
        };
        profile
    }

    fn output() -> Output {
        Output::new("never".to_string(), false)
    }

    #[test]
    fn json_export_round_trips_profile_data() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let path = temp.path().join("profile.json");
        let expected = sample_profile();
        ProfileExporter::new(output())
            .export_json(&expected, &path)
            .expect("export JSON");

        let exported: Profile = serde_json::from_slice(&std::fs::read(path).expect("read export"))
            .expect("parse exported JSON");
        assert_eq!(exported.name, "developer");
        assert_eq!(exported.description, "Rust development tools");
        assert_eq!(exported.packages.system[0].name, "git");
        assert_eq!(exported.packages.system[0].version.as_deref(), Some("2.45"));
    }

    #[test]
    fn toml_export_round_trips_profile_data() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let path = temp.path().join("profile.toml");
        ProfileExporter::new(output())
            .export_toml(&sample_profile(), &path)
            .expect("export TOML");

        let exported: Profile =
            toml::from_str(&std::fs::read_to_string(path).expect("read export"))
                .expect("parse exported TOML");
        assert_eq!(exported.name, "developer");
        assert_eq!(exported.packages.system[0].source.as_deref(), Some("apt"));
    }

    #[test]
    fn shell_export_is_written_with_expected_commands_and_permissions() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let path = temp.path().join("profile.sh");
        ProfileExporter::new(output())
            .export_shell(&sample_profile(), &path)
            .expect("export shell script");

        let contents = std::fs::read_to_string(&path).expect("read shell script");
        assert!(contents.starts_with("#!/bin/bash\n"));
        assert!(contents.contains("pkmgr install"));
        assert!(contents.contains("git@2.45"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(path)
                    .expect("script metadata")
                    .permissions()
                    .mode()
                    & 0o111,
                0o100
            );
        }
    }

    #[test]
    fn shell_and_docker_exports_include_supported_profile_sections_safely() {
        use crate::profile::{BinarySpec, ProfileRepository};
        let temp = tempfile::tempdir().expect("temporary directory");
        let mut profile = sample_profile();
        profile.name = "developer\nworkstation".to_string();
        profile.description = "tools\nfor work".to_string();
        profile
            .environment
            .insert("SAFE_VALUE".to_string(), "a\"b$HOME".to_string());
        profile.repositories.push(ProfileRepository {
            url: "https://repo.example/packages".to_string(),
            name: Some("example".to_string()),
            enabled: true,
            priority: 100,
            gpg_key_url: None,
        });
        profile.packages.languages.insert(
            "python".to_string(),
            vec![PackageSpec {
                name: "pytest".to_string(),
                version: Some("8.0".to_string()),
                source: None,
                options: HashMap::new(),
            }],
        );
        profile.packages.binaries.push(BinarySpec {
            repository: "example/tool".to_string(),
            version: Some("v1.2.3".to_string()),
            asset_pattern: None,
        });
        let shell_path = temp.path().join("profile.sh");
        ProfileExporter::new(output())
            .export_shell(&profile, &shell_path)
            .expect("export shell");
        let shell = fs::read_to_string(shell_path).expect("read shell export");
        for expected in [
            "# pkmgr profile: developer\n# pkmgr profile: workstation",
            "# tools\n# for work",
            "pkmgr repos add 'https://repo.example/packages'",
            "pkmgr 'python' install 'pytest@8.0'",
            "pkmgr binary install 'example/tool@v1.2.3'",
        ] {
            assert!(
                shell.contains(expected),
                "missing shell section: {expected}"
            );
        }

        let docker_path = temp.path().join("Dockerfile");
        ProfileExporter::new(output())
            .export_dockerfile(&profile, &docker_path)
            .expect("export Dockerfile");
        let docker = fs::read_to_string(docker_path).expect("read Dockerfile");
        assert!(docker.contains("ENV SAFE_VALUE=\"a\\\"b\\$HOME\""));
        assert!(docker.contains("pkmgr repos add 'https://repo.example/packages'"));
        assert!(docker.contains("'git@2.45'"));
        assert!(docker.contains("pkmgr 'python' install 'pytest@8.0'"));
        assert!(docker.contains("pkmgr binary install 'example/tool@v1.2.3'"));
        assert!(docker.ends_with("CMD [\"/bin/bash\"]\n"));
    }

    #[test]
    fn shell_export_rejects_profile_commands() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let mut profile = sample_profile();
        profile
            .scripts
            .pre_install
            .push("touch /tmp/profile-ran".into());
        let shell_path = temp.path().join("profile.sh");

        let error = ProfileExporter::new(output())
            .export_shell(&profile, &shell_path)
            .expect_err("profile commands must not be exported as shell code");

        assert!(error.to_string().contains("does not execute commands"));
        assert!(!shell_path.exists());
    }

    #[test]
    fn docker_export_rejects_environment_values_that_break_instruction_boundaries() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let path = temp.path().join("Dockerfile");
        let mut profile = sample_profile();
        profile
            .environment
            .insert("SAFE".to_string(), "first\nsecond".to_string());
        assert!(
            ProfileExporter::new(output())
                .export_dockerfile(&profile, &path)
                .is_err()
        );
        profile.environment.clear();
        profile
            .environment
            .insert("BAD-NAME".to_string(), "value".to_string());
        assert!(
            ProfileExporter::new(output())
                .export_dockerfile(&profile, &path)
                .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn data_exports_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().expect("temporary directory");
        let path = temp.path().join("profile.json");
        ProfileExporter::new(output())
            .export_json(&sample_profile(), &path)
            .expect("export JSON");
        assert_eq!(
            std::fs::metadata(path)
                .expect("export metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    #[test]
    fn export_format_parser_accepts_supported_formats_and_rejects_unknown_values() {
        assert!(matches!(
            "json".parse::<ExportFormat>(),
            Ok(ExportFormat::Json)
        ));
        assert!(matches!(
            "sh".parse::<ExportFormat>(),
            Ok(ExportFormat::Shell)
        ));
        assert!("unknown".parse::<ExportFormat>().is_err());
    }

    #[test]
    fn shell_export_quotes_values_and_rejects_invalid_environment_names() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let path = temp.path().join("profile.sh");
        let mut profile = sample_profile();
        profile.environment.insert(
            "SAFE_VALUE".to_string(),
            "$(touch /tmp/nope) ' value".to_string(),
        );
        ProfileExporter::new(output())
            .export_shell(&profile, &path)
            .expect("export escaped shell value");
        let contents = std::fs::read_to_string(&path).expect("read shell script");
        assert!(contents.contains("export SAFE_VALUE='$(touch /tmp/nope) '\\'' value'"));

        profile
            .environment
            .insert("BAD;NAME".to_string(), "value".to_string());
        assert!(
            ProfileExporter::new(output())
                .export_shell(&profile, &path)
                .is_err()
        );
    }
}
