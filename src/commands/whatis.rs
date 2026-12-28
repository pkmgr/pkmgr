use crate::commands::Cli;
use crate::common::i18n::{text, text_with};
use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use anyhow::{Context, Result};
use std::process::Command;

pub async fn execute(package: String, _cli: &Cli, _config: &Config, output: &Output) -> Result<()> {
    output.print_header(&text_with(
        "commands.whatis.header",
        &[("package", &package)],
    ));

    let mut found_info = false;

    // Check system man pages first
    output.info(&text("commands.whatis.check_system_docs"));
    if let Some(man_desc) = get_man_description(&package) {
        output.success(&text("commands.whatis.system_docs_found"));
        output.info(&text_with(
            "commands.whatis.man_description",
            &[("description", &man_desc)],
        ));
        found_info = true;
    }

    // Check package manager information
    let platform_info = PlatformInfo::detect_async().await?;
    let package_manager = PackageManagerFactory::create(&platform_info)
        .with_context(|| text("commands.whatis.manager_create_failed"))?;

    output.info(&text_with(
        "commands.whatis.check_manager",
        &[("manager", package_manager.name())],
    ));

    match package_manager.info(&package).await {
        Ok(Some(info)) => {
            found_info = true;
            output.success(&text_with(
                "commands.whatis.found_manager",
                &[("manager", package_manager.name())],
            ));

            output.info(&text_with("commands.whatis.name", &[("name", &info.name)]));
            output.info(&text_with(
                "commands.whatis.version",
                &[("version", &info.version)],
            ));

            if let Some(description) = &info.description {
                output.info(&text_with(
                    "commands.whatis.description",
                    &[("description", description)],
                ));
            } else {
                output.info(&text("commands.whatis.no_description"));
            }

            output.info(&text_with(
                "commands.whatis.source",
                &[("source", &info.source)],
            ));
            output.info(&text(if info.installed {
                "commands.whatis.status_installed"
            } else {
                "commands.whatis.status_available"
            }));
        }
        Ok(None) => {
            output.info(&text_with(
                "commands.whatis.not_found",
                &[("package", &package), ("manager", package_manager.name())],
            ));
        }
        Err(e) => {
            output.warn(&text_with(
                "commands.whatis.manager_error",
                &[("reason", &e.to_string())],
            ));
        }
    }

    // Check language-specific package managers
    output.info(&text("commands.whatis.check_language_managers"));
    check_language_packages(&package, output, &mut found_info).await;

    // If nothing found, try searching
    if !found_info {
        output.warn(&text_with(
            "commands.whatis.description_not_found",
            &[("package", &package)],
        ));
        output.info(&text("commands.whatis.search_similar"));

        match package_manager.search(&package).await {
            Ok(search_result) => {
                if !search_result.packages.is_empty() {
                    output.info(&text("commands.whatis.similar_found"));
                    for (i, pkg) in search_result.packages.iter().take(5).enumerate() {
                        let desc = pkg.description.as_deref().unwrap_or("No description");
                        output.info(&text_with(
                            "commands.whatis.similar_result",
                            &[
                                ("index", &(i + 1).to_string()),
                                ("name", &pkg.name),
                                ("description", desc),
                            ],
                        ));
                    }
                } else {
                    output.info(&text("commands.whatis.no_similar"));
                }
            }
            Err(e) => {
                output.warn(&text_with(
                    "commands.whatis.search_failed",
                    &[("reason", &e.to_string())],
                ));
            }
        }

        output.info(&text_with(
            "commands.whatis.search_hint",
            &[("package", &package)],
        ));
    }

    Ok(())
}

fn get_man_description(package: &str) -> Option<String> {
    // Try to get one-line description from whatis command
    #[cfg(unix)]
    {
        if let Ok(output) = Command::new("whatis").arg(package).output()
            && output.status.success()
            && let Ok(result) = String::from_utf8(output.stdout)
        {
            let first_line = result.lines().next().unwrap_or("").trim();
            if !first_line.is_empty() && !first_line.contains("nothing appropriate") {
                return Some(first_line.to_string());
            }
        }

        // Try man -f as fallback
        if let Ok(output) = Command::new("man").args(["-f", package]).output()
            && output.status.success()
            && let Ok(result) = String::from_utf8(output.stdout)
        {
            let first_line = result.lines().next().unwrap_or("").trim();
            if !first_line.is_empty() {
                return Some(first_line.to_string());
            }
        }
    }

    None
}

async fn check_language_packages(package: &str, output: &Output, found_info: &mut bool) {
    // Check PyPI
    if let Ok(pip_output) = Command::new("pip").args(["show", package]).output()
        && pip_output.status.success()
    {
        let output_str = String::from_utf8_lossy(&pip_output.stdout);
        if let Some(summary_line) = output_str.lines().find(|line| line.starts_with("Summary:")) {
            let summary = summary_line.strip_prefix("Summary:").unwrap_or("").trim();
            if !summary.is_empty() {
                *found_info = true;
                output.success(&text("commands.whatis.python_found"));
                output.info(&text_with(
                    "commands.whatis.python_summary",
                    &[("summary", summary)],
                ));
            }
        }
    }

    // Check npm
    if let Ok(npm_output) = Command::new("npm")
        .args(["info", package, "description", "--silent"])
        .output()
        && npm_output.status.success()
    {
        let description = String::from_utf8_lossy(&npm_output.stdout)
            .trim()
            .to_string();
        if !description.is_empty() && description != "undefined" {
            *found_info = true;
            output.success(&text("commands.whatis.npm_found"));
            output.info(&text_with(
                "commands.whatis.npm_description",
                &[("description", &description)],
            ));
        }
    }

    // Check Ruby gems
    if let Ok(gem_output) = Command::new("gem")
        .args(["specification", package, "--remote"])
        .output()
        && gem_output.status.success()
    {
        let output_str = String::from_utf8_lossy(&gem_output.stdout);
        if let Some(summary_line) = output_str
            .lines()
            .find(|line| line.trim().starts_with("summary:"))
        {
            let summary = summary_line.split(':').nth(1).unwrap_or("").trim();
            if !summary.is_empty() {
                *found_info = true;
                output.success(&text("commands.whatis.ruby_found"));
                output.info(&text_with(
                    "commands.whatis.ruby_summary",
                    &[("summary", summary)],
                ));
            }
        }
    }

    // Check Cargo crates
    if let Ok(cargo_output) = Command::new("cargo")
        .args(["search", package, "--limit", "1"])
        .output()
        && cargo_output.status.success()
    {
        let output_str = String::from_utf8_lossy(&cargo_output.stdout);
        if let Some(first_line) = output_str.lines().next()
            && first_line.contains(package)
        {
            *found_info = true;
            output.success(&text("commands.whatis.rust_found"));
            output.info(&text_with(
                "commands.whatis.rust_summary",
                &[("summary", first_line.trim())],
            ));
        }
    }
}
