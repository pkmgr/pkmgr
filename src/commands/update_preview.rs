use crate::core::process::Command;
use crate::ui::output::Output;
use anyhow::{Context, Result};
use std::process::Output as ProcessOutput;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Update {
    name: String,
    current: Option<String>,
    candidate: Option<String>,
    source: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parser {
    Apt,
    Dnf,
    Pacman,
    Homebrew,
}

fn parser_for(manager: &str) -> Option<Parser> {
    match manager {
        "apt" => Some(Parser::Apt),
        "dnf" => Some(Parser::Dnf),
        "pacman" => Some(Parser::Pacman),
        "homebrew" => Some(Parser::Homebrew),
        _ => None,
    }
}

pub(super) async fn execute(
    manager: &str,
    requested: Option<&[String]>,
    output: &Output,
) -> Result<()> {
    output.print_header(&crate::common::i18n::text("commands.update.preview.header"));
    let Some(parser) = parser_for(manager) else {
        output.warn(&crate::common::i18n::text_with(
            "commands.update.preview.unsupported",
            &[("manager", manager)],
        ));
        return Ok(());
    };

    let (program, base_args) = match parser {
        Parser::Apt => ("apt", vec!["list", "--upgradable"]),
        Parser::Dnf => ("dnf", vec!["--quiet", "check-update"]),
        Parser::Pacman => ("pacman", vec!["-Qu"]),
        Parser::Homebrew => ("brew", vec!["outdated", "--json=v2"]),
    };
    let mut command = Command::new(program);
    command.args(base_args);
    if parser == Parser::Dnf
        && let Some(names) = requested
    {
        command.args(names);
    }
    if parser == Parser::Homebrew {
        command.env("HOMEBREW_NO_AUTO_UPDATE", "1");
    }
    let result = command
        .output()
        .await
        .with_context(|| format!("failed to query {manager} update metadata"))?;
    let updates = parse_output(parser, &result)?;
    let updates = filter_requested(updates, requested);
    if updates.is_empty() {
        if requested.is_some_and(|names| !names.is_empty()) {
            output.info(&crate::common::i18n::text(
                "commands.update.preview.none_selected",
            ));
        } else {
            output.info(&crate::common::i18n::text("commands.update.preview.none"));
        }
        return Ok(());
    }

    for update in updates {
        let unavailable = crate::common::i18n::text("commands.update.preview.unavailable");
        output.info(&crate::common::i18n::text_with(
            "commands.update.preview.row",
            &[
                ("package", &update.name),
                ("current", update.current.as_deref().unwrap_or(&unavailable)),
                (
                    "candidate",
                    update.candidate.as_deref().unwrap_or(&unavailable),
                ),
                ("source", update.source.as_deref().unwrap_or(&unavailable)),
            ],
        ));
    }
    Ok(())
}

fn parse_output(parser: Parser, result: &ProcessOutput) -> Result<Vec<Update>> {
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    let accepted =
        result.status.success() || (parser == Parser::Dnf && result.status.code() == Some(100));
    if !accepted {
        anyhow::bail!("update metadata query failed: {}", stderr.trim());
    }
    let updates = match parser {
        Parser::Apt => parse_apt(&stdout),
        Parser::Dnf => parse_dnf(&stdout),
        Parser::Pacman => parse_pacman(&stdout),
        Parser::Homebrew => parse_homebrew(&stdout)?,
    };
    if updates.is_empty() && !stdout.trim().is_empty() {
        let recognized_empty = match parser {
            Parser::Apt => stdout
                .lines()
                .all(|line| line.trim().is_empty() || line.trim().starts_with("Listing...")),
            Parser::Dnf => stdout.lines().all(|line| {
                let line = line.trim();
                line.is_empty() || line.starts_with("Last metadata expiration")
            }),
            Parser::Pacman => false,
            Parser::Homebrew => true,
        };
        if !recognized_empty {
            anyhow::bail!("package manager returned update metadata that could not be parsed");
        }
    }
    Ok(updates)
}

fn filter_requested(updates: Vec<Update>, requested: Option<&[String]>) -> Vec<Update> {
    let Some(requested) = requested.filter(|names| !names.is_empty()) else {
        return updates;
    };
    updates
        .into_iter()
        .filter(|update| requested.iter().any(|name| name == &update.name))
        .collect()
}

fn parse_apt(text: &str) -> Vec<Update> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with("Listing...") {
                return None;
            }
            let (name, rest) = line.split_once('/')?;
            let mut fields = rest.split_whitespace();
            let source = fields.next()?;
            let candidate = fields.next()?;
            let current = line
                .split_once("[upgradable from: ")
                .and_then(|(_, value)| value.strip_suffix(']'));
            Some(Update {
                name: name.to_owned(),
                current: current.map(str::to_owned),
                candidate: Some(candidate.to_owned()),
                source: Some(source.to_owned()),
            })
        })
        .collect()
}

fn parse_dnf(text: &str) -> Vec<Update> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let name_arch = fields.next()?;
            let candidate = fields.next()?;
            let source = fields.next()?;
            if name_arch.starts_with("Last metadata expiration")
                || name_arch.starts_with("Obsoleting")
            {
                return None;
            }
            let name = name_arch
                .rsplit_once('.')
                .map_or(name_arch, |(name, _)| name);
            Some(Update {
                name: name.to_owned(),
                current: None,
                candidate: Some(candidate.to_owned()),
                source: Some(source.to_owned()),
            })
        })
        .collect()
}

fn parse_pacman(text: &str) -> Vec<Update> {
    text.lines()
        .filter_map(|line| {
            let (name, versions) = line.split_once(' ')?;
            let (current, candidate) = versions.trim().split_once(" -> ")?;
            Some(Update {
                name: name.to_owned(),
                current: Some(current.to_owned()),
                candidate: Some(candidate.to_owned()),
                source: None,
            })
        })
        .collect()
}

fn parse_homebrew(text: &str) -> Result<Vec<Update>> {
    let data = serde_json::from_str::<serde_json::Value>(text)
        .context("Homebrew returned invalid update metadata")?;
    let updates = ["formulae", "casks"]
        .into_iter()
        .filter_map(|key| data.get(key).and_then(serde_json::Value::as_array))
        .flatten()
        .filter_map(|item| {
            let name = item
                .get("name")
                .or_else(|| item.get("token"))
                .and_then(serde_json::Value::as_str)?;
            let candidate = item
                .get("current_version")
                .and_then(serde_json::Value::as_str);
            let current = item
                .get("installed_versions")
                .and_then(serde_json::Value::as_array)
                .and_then(|versions| versions.first())
                .and_then(serde_json::Value::as_str);
            let source = item.get("tap").and_then(serde_json::Value::as_str);
            Some(Update {
                name: name.to_owned(),
                current: current.map(str::to_owned),
                candidate: candidate.map(str::to_owned),
                source: source.map(str::to_owned),
            })
        })
        .collect::<Vec<_>>();
    Ok(updates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apt_preview_keeps_versions_and_repository_source() {
        let updates = parse_apt("Listing...\nfoo/stable 2.0 amd64 [upgradable from: 1.0]\n");
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].name, "foo");
        assert_eq!(updates[0].current.as_deref(), Some("1.0"));
        assert_eq!(updates[0].candidate.as_deref(), Some("2.0"));
        assert_eq!(updates[0].source.as_deref(), Some("stable"));
    }

    #[test]
    fn pacman_preview_and_requested_filter_show_only_planned_updates() {
        let updates = parse_pacman("foo 1.0 -> 2.0\nbar 3 -> 4\n");
        let selected = filter_requested(updates, Some(&["bar".to_owned()]));
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].name, "bar");
        assert_eq!(selected[0].candidate.as_deref(), Some("4"));
        assert_eq!(selected[0].source, None);
    }

    #[test]
    fn only_managers_with_a_read_only_update_query_are_supported() {
        assert_eq!(parser_for("apt"), Some(Parser::Apt));
        assert_eq!(parser_for("native"), None);
        assert_eq!(parser_for("scoop"), None);
    }
}
