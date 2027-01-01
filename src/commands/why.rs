use crate::common::i18n::{text, text_with};
use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::core::process::Command;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use anyhow::{Context, Result};
use std::collections::BTreeSet;

pub async fn execute(
    package: String,
    reverse: bool,
    _config: &Config,
    output: &Output,
) -> Result<()> {
    crate::managers::validate_package_argument(&package, false)?;
    output.print_header(&text_with("commands.info.header", &[("package", &package)]));

    let platform = PlatformInfo::detect_async().await?;
    let manager = PackageManagerFactory::create(&platform)
        .context(text("commands.info.manager_create_failed"))?;
    let installed = manager.list_installed().await?;
    let Some(info) = installed
        .iter()
        .find(|item| item.name == package)
        .or_else(|| {
            installed
                .iter()
                .find(|item| item.name.eq_ignore_ascii_case(&package))
        })
    else {
        output.warn(&text_with(
            "commands.info.not_found",
            &[("package", &package), ("manager", manager.name())],
        ));
        return Ok(());
    };

    output.success(&text_with("commands.info.found", &[("name", &info.name)]));
    output.info(&text_with(
        "commands.info.version",
        &[("version", &info.version)],
    ));
    output.info(&text_with(
        "commands.info.source",
        &[("source", &info.source)],
    ));

    let reason = install_reason(manager.name(), &info.name).await;
    output.info(&text_with(
        "commands.why.install_reason",
        &[(
            "reason",
            &reason.unwrap_or_else(|| text("commands.why.unavailable")),
        )],
    ));

    if reverse {
        match reverse_dependencies(manager.name(), &info.name).await {
            Some(packages) if packages.is_empty() => {
                output.info(&text("commands.why.reverse_none"));
            }
            Some(packages) => {
                output.info(&text_with(
                    "commands.why.reverse_dependencies",
                    &[(
                        "packages",
                        &packages.into_iter().collect::<Vec<_>>().join(", "),
                    )],
                ));
            }
            None => output.info(&text("commands.why.reverse_unavailable")),
        }
    }
    Ok(())
}

async fn install_reason(manager: &str, package: &str) -> Option<String> {
    match manager {
        "apt" => {
            let output = query("apt-mark", &["showmanual"] as &[&str]).await?;
            let manual = output.lines().any(|line| line.trim() == package);
            Some(if manual {
                text("commands.why.explicit")
            } else {
                text("commands.why.dependency")
            })
        }
        "dnf" => {
            let output = query(
                "dnf",
                &["repoquery", "--userinstalled", "--qf", "%{name}", package],
            )
            .await?;
            let explicit = output
                .lines()
                .map(str::trim)
                .any(|line| package_line_matches(line, package));
            Some(if explicit {
                text("commands.why.explicit")
            } else {
                text("commands.why.dependency")
            })
        }
        "pacman" => {
            let output = query("pacman", &["-Qi", package]).await?;
            parse_pacman_reason(&output)
        }
        _ => None,
    }
}

async fn reverse_dependencies(manager: &str, package: &str) -> Option<BTreeSet<String>> {
    match manager {
        "apt" => {
            let output = query("apt-cache", &["rdepends", "--installed", "--", package]).await?;
            parse_apt_reverse_dependencies(&output, package)
        }
        "dnf" => {
            let output = query(
                "dnf",
                &[
                    "repoquery",
                    "--installed",
                    "--whatrequires",
                    "--qf",
                    "%{name}",
                    package,
                ],
            )
            .await?;
            parse_package_lines(&output, package)
        }
        "pacman" => {
            let output = query("pacman", &["-Qi", package]).await?;
            parse_pacman_required_by(&output, package)
        }
        "homebrew" => {
            let output = query("brew", &["uses", "--installed", package]).await?;
            Some(parse_package_lines(&output, package).unwrap_or_default())
        }
        _ => None,
    }
}

async fn query(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().await.ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn parse_pacman_reason(output: &str) -> Option<String> {
    let line = output.lines().find(|line| {
        line.split_once(':')
            .is_some_and(|(label, _)| label.trim() == "Install Reason")
    })?;
    let (_, value) = line.split_once(':')?;
    match value.trim() {
        "Explicitly installed" => Some(text("commands.why.explicit")),
        "Installed as a dependency" => Some(text("commands.why.dependency")),
        _ => None,
    }
}

fn parse_pacman_required_by(output: &str, package: &str) -> Option<BTreeSet<String>> {
    let line = output.lines().find(|line| {
        line.split_once(':')
            .is_some_and(|(label, _)| label.trim() == "Required By")
    })?;
    let (_, value) = line.split_once(':')?;
    Some(
        value
            .split_whitespace()
            .filter(|name| *name != "None" && !name.eq_ignore_ascii_case(package))
            .map(str::to_owned)
            .collect(),
    )
}

fn parse_apt_reverse_dependencies(output: &str, package: &str) -> Option<BTreeSet<String>> {
    let (_, body) = output.split_once("Reverse Depends:")?;
    Some(
        body.lines()
            .map(str::trim)
            .filter_map(|line| line.split_whitespace().next())
            .map(|name| name.split(':').next().unwrap_or(name))
            .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case(package))
            .map(str::to_owned)
            .collect(),
    )
}

fn parse_package_lines(output: &str, package: &str) -> Option<BTreeSet<String>> {
    Some(
        output
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .filter(|line| !package_line_matches(line, package))
            .map(str::to_owned)
            .collect(),
    )
}

fn package_line_matches(line: &str, package: &str) -> bool {
    line == package
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacman_reason_parser_recognizes_only_known_values() {
        assert_eq!(
            parse_pacman_reason("Install Reason : Explicitly installed\n"),
            Some("explicitly installed".to_owned())
        );
        assert_eq!(
            parse_pacman_reason("Install Reason : Installed as a dependency\n"),
            Some("installed as a dependency".to_owned())
        );
        assert_eq!(parse_pacman_reason("Install Reason : Unknown\n"), None);
    }

    #[test]
    fn reverse_dependency_parsers_exclude_the_subject_and_empty_values() {
        assert_eq!(
            parse_apt_reverse_dependencies("pkg\nReverse Depends:\n  app\n  pkg:any\n", "pkg"),
            Some(BTreeSet::from(["app".to_owned()]))
        );
        assert_eq!(
            parse_pacman_required_by("Required By : app tool\n", "pkg"),
            Some(BTreeSet::from(["app".to_owned(), "tool".to_owned()]))
        );
        assert_eq!(
            parse_package_lines("\napp\n", "pkg"),
            Some(BTreeSet::from(["app".to_owned()]))
        );
    }

    #[test]
    fn package_line_matching_does_not_match_prefix_collisions() {
        assert!(!package_line_matches("pkg.x86_64", "pkg"));
        assert!(!package_line_matches("pkg-tools", "pkg"));
        assert!(!package_line_matches("pkg2", "pkg"));
    }
}
