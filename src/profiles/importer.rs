use super::Profile;
use crate::ui::output::Output;
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::Path;

pub struct ProfileImporter {
    output: Output,
}

impl ProfileImporter {
    pub fn new(output: Output) -> Self {
        Self { output }
    }

    /// Import a profile from a local file
    pub async fn import(&self, source: &str, name: Option<String>) -> Result<()> {
        self.output.progress(&crate::common::i18n::text_with(
            "domain.profiles.importer.importing.profile.from",
            &[("value0", source)],
        ));

        if source.starts_with("http://") || source.starts_with("https://") {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.profiles.importer.remote.profile.imports.are.disabled.download.the.profil"
                )
            );
        }
        let profile = self.import_from_file(Path::new(source))?;

        // Override name if specified
        let mut profile = profile;
        if let Some(name) = name {
            profile.name = name;
        }

        // Check if profile already exists
        if Profile::list_all()?.contains(&profile.name) {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.profiles.already_exists",
                    &[("name", &profile.name)]
                )
            );
        }

        // Save the profile
        profile.save()?;

        self.output.success(&crate::common::i18n::text_with(
            "domain.profiles.importer.profile.imported.successfully",
            &[("value0", &profile.name.to_string())],
        ));

        Ok(())
    }

    /// Import from a local file
    fn import_from_file(&self, path: &Path) -> Result<Profile> {
        if !path.exists() {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.profiles.file_not_found",
                    &[("path", &path.display().to_string())]
                )
            );
        }

        let content = fs::read_to_string(path).context(crate::common::i18n::text(
            "domain.profiles.importer.failed.to.read.profile.file",
        ))?;

        // Try to detect format and parse
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            self.parse_json(&content)
        } else {
            // Default to TOML
            self.parse_toml(&content)
        }
    }

    /// Parse TOML format
    fn parse_toml(&self, content: &str) -> Result<Profile> {
        toml::from_str(content).context(crate::common::i18n::text(
            "domain.profiles.importer.failed.to.parse.profile.as.toml",
        ))
    }

    /// Parse JSON format
    fn parse_json(&self, content: &str) -> Result<Profile> {
        serde_json::from_str(content).context(crate::common::i18n::text(
            "domain.profiles.importer.failed.to.parse.profile.as.json",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{PackageSpec, ProfilePackages};
    use std::collections::HashMap;

    fn sample_profile() -> Profile {
        let mut profile = Profile::new("portable".to_string())
            .with_description("Portable package set".to_string());
        profile.packages = ProfilePackages {
            system: vec![PackageSpec {
                name: "curl".to_string(),
                version: None,
                source: None,
                options: HashMap::new(),
            }],
            ..ProfilePackages::default()
        };
        profile
    }

    fn importer() -> ProfileImporter {
        ProfileImporter::new(Output::new("never".to_string(), false))
    }

    #[test]
    fn parses_valid_json_and_toml_profiles() {
        let profile = sample_profile();
        let json = serde_json::to_string(&profile).expect("serialize JSON");
        let toml = toml::to_string(&profile).expect("serialize TOML");

        let parsed_json = importer().parse_json(&json).expect("parse JSON");
        let parsed_toml = importer().parse_toml(&toml).expect("parse TOML");
        assert_eq!(parsed_json.name, "portable");
        assert_eq!(parsed_json.packages.system[0].name, "curl");
        assert_eq!(parsed_toml.name, "portable");
        assert_eq!(parsed_toml.description, "Portable package set");
    }

    #[test]
    fn rejects_malformed_and_incompatible_profiles() {
        assert!(importer().parse_json("{broken").is_err());
        assert!(importer().parse_toml("name = 4").is_err());
    }

    #[test]
    fn imports_json_and_toml_files_from_temporary_storage() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let profile = sample_profile();
        let json_path = temp.path().join("profile.json");
        let toml_path = temp.path().join("profile.toml");
        std::fs::write(
            &json_path,
            serde_json::to_string(&profile).expect("serialize JSON"),
        )
        .expect("write JSON profile");
        std::fs::write(
            &toml_path,
            toml::to_string(&profile).expect("serialize TOML"),
        )
        .expect("write TOML profile");

        assert_eq!(
            importer()
                .import_from_file(&json_path)
                .expect("import JSON file")
                .name,
            "portable"
        );
        assert_eq!(
            importer()
                .import_from_file(&toml_path)
                .expect("import TOML file")
                .packages
                .system[0]
                .name,
            "curl"
        );
    }

    #[test]
    fn reports_missing_and_unsupported_input_files() {
        let temp = tempfile::tempdir().expect("temporary directory");
        assert!(
            importer()
                .import_from_file(&temp.path().join("missing.json"))
                .is_err()
        );

        let unsupported_path = temp.path().join("profile.unsupported");
        std::fs::write(&unsupported_path, "invalid profile\n").expect("write unsupported profile");
        assert!(importer().import_from_file(&unsupported_path).is_err());
    }

    #[tokio::test]
    async fn refuses_remote_profile_imports() {
        let error = importer()
            .import("https://127.0.0.1/private", None)
            .await
            .expect_err("remote sources must not be fetched");
        assert!(
            error
                .to_string()
                .contains("Remote profile imports are disabled")
        );
    }
}
