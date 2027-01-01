use crate::commands::Cli;
use crate::core::config::Config;
use crate::profile::exporter::{ExportFormat, ProfileExporter};
use crate::profile::importer::ProfileImporter;
use crate::profile::manager::ProfileManager;
use crate::ui::output::Output;
use anyhow::Result;
use clap::Subcommand;
use std::path::PathBuf;

#[derive(Debug, Subcommand, Clone)]
pub enum ProfileCommands {
    /// List all profiles
    List {
        /// Show specific profile details
        #[arg(long)]
        name: Option<String>,
    },

    /// Create new profile
    Create {
        /// Profile name
        name: String,

        /// Create from template (development, server, minimal, security, data-science, devops)
        #[arg(long)]
        from_template: Option<String>,

        /// Copy current system state
        #[arg(long)]
        copy_current: bool,
    },

    /// Switch to profile
    Use {
        /// Profile name
        name: String,
    },

    /// Remove profile
    Remove {
        /// Profile name
        name: String,
    },

    /// Edit profile in $EDITOR
    Edit {
        /// Profile name
        name: String,
    },

    /// Compare two profiles
    Diff {
        /// First profile
        profile1: String,

        /// Second profile
        profile2: String,
    },

    /// Export profile to file
    Export {
        /// Profile name
        name: String,

        /// Output file path
        #[arg(short, long)]
        output: PathBuf,

        /// Export format (toml, json, shell, dockerfile)
        #[arg(short, long, default_value = "toml")]
        format: String,
    },

    /// Import profile from file
    Import {
        /// Local TOML or JSON file path
        source: String,

        /// Override profile name
        #[arg(long)]
        name: Option<String>,
    },

    /// Apply profile (install all packages)
    Apply {
        /// Profile name
        name: String,

        /// Skip confirmation
        #[arg(long)]
        yes: bool,
    },

    /// Compare and apply a desired-state profile
    Sync { name: String },

    /// Show available templates
    Templates,
}

pub async fn execute(
    cmd: ProfileCommands,
    cli: &Cli,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    let mut manager = ProfileManager::new(output.clone());

    match cmd {
        ProfileCommands::List { name } => {
            if let Some(name) = name {
                manager.show(&name)?;
            } else {
                manager.list()?;
            }
        }

        ProfileCommands::Create {
            name,
            from_template,
            copy_current,
        } => {
            manager.create(&name, from_template, copy_current).await?;
        }

        ProfileCommands::Use { name } => {
            manager.use_profile(&name).await?;
        }

        ProfileCommands::Remove { name } => {
            manager.remove(&name)?;
        }

        ProfileCommands::Edit { name } => {
            manager.edit(&name)?;
        }

        ProfileCommands::Diff { profile1, profile2 } => {
            manager.diff(&profile1, &profile2)?;
        }

        ProfileCommands::Export {
            name,
            output: output_path,
            format,
        } => {
            let exporter = ProfileExporter::new(output.clone());
            let format = format.parse::<ExportFormat>()?;
            exporter.export(&name, &output_path, format)?;
        }

        ProfileCommands::Import { source, name } => {
            let importer = ProfileImporter::new(output.clone());
            importer.import(&source, name).await?;
        }

        ProfileCommands::Apply { name, yes } => {
            if !yes {
                output.warn(&profile_apply_warning(&name));

                let prompt = output.prompt();
                if !prompt.confirm(&crate::common::i18n::text("commands.profile.confirm_apply"))? {
                    output.info(&crate::common::i18n::text("commands.profile.cancelled"));
                    return Ok(());
                }
            }

            manager.apply(&name).await?;
        }

        ProfileCommands::Sync { name } => {
            manager.sync(&name, cli.yes, cli.dry_run).await?;
        }

        ProfileCommands::Templates => {
            show_templates(output)?;
        }
    }

    Ok(())
}

fn show_templates(output: &Output) -> Result<()> {
    use crate::profile::get_profile_templates;

    output.section(&crate::common::i18n::text(
        "commands.profile.templates_title",
    ));

    let templates = get_profile_templates();

    for (name, profile) in templates {
        output.info(&crate::common::i18n::text_with(
            "commands.profile.template",
            &[("name", &name), ("description", &profile.description)],
        ));

        // Show some packages as examples
        let pkg_count = profile.packages.system.len()
            + profile
                .packages
                .languages
                .values()
                .map(|v| v.len())
                .sum::<usize>()
            + profile.packages.binaries.len();

        if pkg_count > 0 {
            output.info(&crate::common::i18n::plural(
                "commands.profile.template_package_count",
                pkg_count as f64,
                &[("count", &output.format_count(pkg_count as u64))],
            ));
        }
    }

    output.info(&crate::common::i18n::text("commands.profile.create_hint"));
    output.info(&crate::common::i18n::text(
        "commands.profile.create_command",
    ));

    Ok(())
}

fn profile_apply_warning(name: &str) -> String {
    crate::common::i18n::text_with("commands.profile.apply_warning", &[("name", name)])
}

#[cfg(test)]
mod tests {
    use super::profile_apply_warning;

    #[test]
    fn profile_apply_confirmation_discloses_that_profile_scripts_do_not_run() {
        assert_eq!(
            profile_apply_warning("developer"),
            "This will apply all supported settings and packages from profile 'developer'. Shell commands stored in a profile are not executed."
        );
    }
}
