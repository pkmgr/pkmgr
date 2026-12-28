use crate::commands::Cli;
use crate::commands::scope::require_system_scope;
use crate::core::config::Config;
use crate::core::platform::Platform;
use crate::repos::{RepositoryType, TrustLevel, manager::RepositoryManager};
use crate::ui::output::Output;
use anyhow::Result;
use clap::Subcommand;

#[derive(Debug, Subcommand, Clone)]
pub enum ReposCommands {
    /// List all configured repositories
    List {
        /// Show specific repository details
        #[arg(long)]
        name: Option<String>,
    },
    /// Add a repository
    Add {
        /// Repository to add (URL, PPA, or package name)
        repo: String,
    },
    /// Remove a repository
    Remove {
        /// Repository name to remove
        repo: String,
    },
    /// Update repository metadata
    Update,
    /// Show repository information
    Info {
        /// Repository name
        repo: String,
    },
}

pub async fn execute(
    cmd: ReposCommands,
    cli: &Cli,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    let platform = Platform::detect()?;
    let manager = RepositoryManager::new(output.clone(), platform);

    match cmd {
        ReposCommands::List { name } => {
            if let Some(name) = name {
                show_repository_details(&manager, &name, output)?;
            } else {
                list_repositories(&manager, output)?;
            }
        }
        ReposCommands::Add { repo } => {
            require_system_scope(cli, "Repository addition")?;
            output.section(&crate::common::i18n::text("commands.repos.add_title"));
            manager.add(&repo).await?;
        }
        ReposCommands::Remove { repo } => {
            require_system_scope(cli, "Repository removal")?;
            output.section(&crate::common::i18n::text("commands.repos.remove_title"));
            manager.remove(&repo).await?;
        }
        ReposCommands::Update => {
            require_system_scope(cli, "Repository metadata update")?;
            output.section(&crate::common::i18n::text("commands.repos.update_title"));
            manager.update_cache().await?;
        }
        ReposCommands::Info { repo } => {
            show_repository_details(&manager, &repo, output)?;
        }
    }

    Ok(())
}

fn list_repositories(manager: &RepositoryManager, output: &Output) -> Result<()> {
    output.section(&crate::common::i18n::text(
        "commands.repos.configured_title",
    ));

    let repos = manager.list()?;

    if repos.is_empty() {
        output.info(&crate::common::i18n::text("commands.repos.none_configured"));
        return Ok(());
    }

    // Group by trust level
    let mut official = Vec::new();
    let mut verified = Vec::new();
    let mut community = Vec::new();
    let mut unknown = Vec::new();

    for repo in repos {
        match repo.metadata.trust_level {
            crate::repos::TrustLevel::Official => official.push(repo),
            crate::repos::TrustLevel::Verified => verified.push(repo),
            crate::repos::TrustLevel::Community => community.push(repo),
            _ => unknown.push(repo),
        }
    }

    if !official.is_empty() {
        output.info(&crate::common::i18n::text("commands.repos.official_title"));
        for repo in official {
            let status = crate::common::i18n::text(if repo.enabled {
                "commands.repos.enabled"
            } else {
                "commands.repos.disabled"
            });
            output.info(&crate::common::i18n::text_with(
                "commands.repos.entry",
                &[
                    ("name", &repo.name),
                    ("url", &repo.url),
                    ("status", &status),
                ],
            ));
        }
    }

    if !verified.is_empty() {
        output.info(&crate::common::i18n::text("commands.repos.verified_title"));
        for repo in verified {
            let status = crate::common::i18n::text(if repo.enabled {
                "commands.repos.enabled"
            } else {
                "commands.repos.disabled"
            });
            let vendor = repo.metadata.vendor.as_ref().unwrap_or(&repo.name);
            output.info(&crate::common::i18n::text_with(
                "commands.repos.vendor_entry",
                &[
                    ("name", &repo.name),
                    ("vendor", vendor),
                    ("url", &repo.url),
                    ("status", &status),
                ],
            ));
        }
    }

    if !community.is_empty() {
        output.info(&crate::common::i18n::text("commands.repos.community_title"));
        for repo in community {
            let status = crate::common::i18n::text(if repo.enabled {
                "commands.repos.enabled"
            } else {
                "commands.repos.disabled"
            });
            output.info(&crate::common::i18n::text_with(
                "commands.repos.entry",
                &[
                    ("name", &repo.name),
                    ("url", &repo.url),
                    ("status", &status),
                ],
            ));
        }
    }

    if !unknown.is_empty() {
        output.info(&crate::common::i18n::text("commands.repos.user_title"));
        for repo in unknown {
            let status = crate::common::i18n::text(if repo.enabled {
                "commands.repos.enabled"
            } else {
                "commands.repos.disabled"
            });
            output.info(&crate::common::i18n::text_with(
                "commands.repos.entry",
                &[
                    ("name", &repo.name),
                    ("url", &repo.url),
                    ("status", &status),
                ],
            ));
        }
    }

    Ok(())
}

fn show_repository_details(manager: &RepositoryManager, name: &str, output: &Output) -> Result<()> {
    let repos = manager.list()?;

    if let Some(repo) = repos.iter().find(|r| r.name == name) {
        output.section(&crate::common::i18n::text_with(
            "commands.repos.details_title",
            &[("name", &repo.name)],
        ));

        output.info(&crate::common::i18n::text_with(
            "commands.repos.url",
            &[("url", &repo.url)],
        ));
        output.info(&crate::common::i18n::text_with(
            "commands.repos.type",
            &[("type", &repository_type_label(&repo.repo_type))],
        ));
        output.info(&crate::common::i18n::text_with(
            "commands.repos.status",
            &[(
                "status",
                &crate::common::i18n::text(if repo.enabled {
                    "commands.repos.enabled"
                } else {
                    "commands.repos.disabled"
                }),
            )],
        ));
        output.info(&crate::common::i18n::text_with(
            "commands.repos.trust_level",
            &[("level", &trust_level_label(&repo.metadata.trust_level))],
        ));

        if let Some(ref vendor) = repo.metadata.vendor {
            output.info(&crate::common::i18n::text_with(
                "commands.repos.vendor",
                &[("vendor", vendor)],
            ));
        }

        if let Some(ref desc) = repo.metadata.description {
            output.info(&crate::common::i18n::text_with(
                "commands.repos.description",
                &[("description", desc)],
            ));
        }

        if !repo.suites.is_empty() {
            output.info(&crate::common::i18n::text_with(
                "commands.repos.suites",
                &[("suites", &repo.suites.join(", "))],
            ));
        }

        if !repo.components.is_empty() {
            output.info(&crate::common::i18n::text_with(
                "commands.repos.components",
                &[("components", &repo.components.join(", "))],
            ));
        }

        if let Some(ref key) = repo.gpg_key {
            output.info(&crate::common::i18n::text("commands.repos.gpg_title"));
            if !key.fingerprint.is_empty() {
                output.info(&crate::common::i18n::text_with(
                    "commands.repos.fingerprint",
                    &[("fingerprint", &key.fingerprint)],
                ));
            }
            if let Some(ref url) = key.key_url {
                output.info(&crate::common::i18n::text_with(
                    "commands.repos.key_url",
                    &[("url", url)],
                ));
            }
            if let Some(expires) = key.expires {
                output.info(&crate::common::i18n::text_with(
                    "commands.repos.expires",
                    &[("date", &crate::format::datetime(&expires))],
                ));
            }

            if repo.is_expired() {
                output.error(&crate::common::i18n::text("commands.repos.key_expired"));
            } else if repo.needs_refresh() {
                output.warn(&crate::common::i18n::text(
                    "commands.repos.key_refresh_needed",
                ));
            }
        }

        if let Some(count) = repo.metadata.package_count {
            output.info(&crate::common::i18n::plural(
                "commands.repos.package_count",
                count as f64,
                &[("count", &output.format_count(count as u64))],
            ));
        }
    } else {
        output.error(&crate::common::i18n::text_with(
            "commands.repos.not_found",
            &[("name", name)],
        ));
    }

    Ok(())
}

fn repository_type_label(repository_type: &RepositoryType) -> String {
    use crate::common::i18n::text;
    match repository_type {
        RepositoryType::Apt => text("commands.repos.types.apt"),
        RepositoryType::Yum => text("commands.repos.types.yum"),
        RepositoryType::Dnf => text("commands.repos.types.dnf"),
        RepositoryType::Zypper => text("commands.repos.types.zypper"),
        RepositoryType::Pacman => text("commands.repos.types.pacman"),
        RepositoryType::Aur => text("commands.repos.types.aur"),
        RepositoryType::Homebrew => text("commands.repos.types.homebrew"),
        RepositoryType::Winget => text("commands.repos.types.winget"),
        RepositoryType::Chocolatey => text("commands.repos.types.chocolatey"),
        RepositoryType::Scoop => text("commands.repos.types.scoop"),
        RepositoryType::Flatpak => text("commands.repos.types.flatpak"),
        RepositoryType::Snap => text("commands.repos.types.snap"),
        RepositoryType::AppImage => text("commands.repos.types.appimage"),
        RepositoryType::Custom(value) => {
            crate::common::i18n::text_with("commands.repos.types.custom", &[("value", value)])
        }
    }
}

fn trust_level_label(level: &TrustLevel) -> String {
    crate::common::i18n::text(match level {
        TrustLevel::Official => "commands.repos.trust.official",
        TrustLevel::Verified => "commands.repos.trust.verified",
        TrustLevel::Community => "commands.repos.trust.community",
        TrustLevel::Corporate => "commands.repos.trust.corporate",
        TrustLevel::Unknown => "commands.repos.trust.unknown",
    })
}
