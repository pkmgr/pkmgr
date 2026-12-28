use crate::commands::Cli;
use crate::common::i18n::{text, text_with};
use crate::core::config::Config;
use crate::core::platform::PlatformInfo;
use crate::managers::PackageManagerFactory;
use crate::ui::output::Output;
use anyhow::{Context, Result};
use std::path::Path;
use std::process::Command;

pub async fn execute(package: String, _cli: &Cli, _config: &Config, output: &Output) -> Result<()> {
    output.print_header(&text_with(
        "commands.where_pkg.header",
        &[("package", &package)],
    ));

    // Check if it's installed as a binary first
    output.info(&text("commands.where_pkg.search_path"));
    let path_locations = find_in_path(&package);

    if !path_locations.is_empty() {
        output.success(&text("commands.where_pkg.found_path"));
        for location in &path_locations {
            output.info(&text_with(
                "commands.where_pkg.path_location",
                &[("path", location)],
            ));
        }
    } else {
        output.info(&text("commands.where_pkg.not_found_path"));
    }

    // Check package manager information
    let platform_info = PlatformInfo::detect_async().await?;
    let package_manager = PackageManagerFactory::create(&platform_info)
        .with_context(|| text("commands.where_pkg.manager_create_failed"))?;

    output.info(&text_with(
        "commands.where_pkg.check_manager",
        &[("manager", package_manager.name())],
    ));

    // Check if package is installed via package manager
    let installed_check = package_manager
        .is_installed(std::slice::from_ref(&package))
        .await?;

    if let Some(is_installed) = installed_check.get(&package) {
        if *is_installed {
            output.success(&text_with(
                "commands.where_pkg.installed",
                &[("package", &package), ("manager", package_manager.name())],
            ));

            // Try to get package info for additional details
            if let Ok(Some(info)) = package_manager.info(&package).await {
                output.info(&text_with(
                    "commands.where_pkg.package",
                    &[("name", &info.name)],
                ));
                output.info(&text_with(
                    "commands.where_pkg.version",
                    &[("version", &info.version)],
                ));
                output.info(&text_with(
                    "commands.where_pkg.managed_by",
                    &[("source", &info.source)],
                ));
            }
        } else {
            output.info(&text_with(
                "commands.where_pkg.not_installed",
                &[("package", &package), ("manager", package_manager.name())],
            ));
        }
    }

    // Check common installation directories
    output.info(&text("commands.where_pkg.check_common"));
    let common_paths = get_common_paths();
    let mut found_in_common = false;

    for path in common_paths {
        let package_path = format!("{}/{}", path, package);
        if Path::new(&package_path).exists() {
            output.info(&text_with(
                "commands.where_pkg.common_path",
                &[("path", &package_path)],
            ));
            found_in_common = true;
        }
    }

    if !found_in_common {
        output.info(&text("commands.where_pkg.not_found_common"));
    }

    // Check language-specific locations
    output.info(&text("commands.where_pkg.check_language"));
    check_language_locations(&package, output);

    // Summary
    if path_locations.is_empty() && !found_in_common {
        output.warn(&text_with(
            "commands.where_pkg.not_found_standard",
            &[("package", &package)],
        ));
        output.info(&text_with(
            "commands.where_pkg.search_hint",
            &[("package", &package)],
        ));
    }

    Ok(())
}

fn find_in_path(package: &str) -> Vec<String> {
    let mut locations = Vec::new();

    if let Ok(path) = std::env::var("PATH") {
        for dir in path.split(':') {
            let package_path = format!("{}/{}", dir, package);
            if Path::new(&package_path).exists() {
                locations.push(package_path);
            }
        }
    }

    // Also check with `which` or `where` command
    #[cfg(unix)]
    {
        if let Ok(output) = Command::new("which").arg(package).output()
            && output.status.success()
            && let Ok(which_result) = String::from_utf8(output.stdout)
        {
            let trimmed = which_result.trim();
            if !trimmed.is_empty() && !locations.contains(&trimmed.to_string()) {
                locations.push(trimmed.to_string());
            }
        }
    }

    #[cfg(windows)]
    {
        if let Ok(output) = Command::new("where").arg(package).output() {
            if output.status.success() {
                if let Ok(where_result) = String::from_utf8(output.stdout) {
                    for line in where_result.lines() {
                        let trimmed = line.trim();
                        if !trimmed.is_empty() && !locations.contains(&trimmed.to_string()) {
                            locations.push(trimmed.to_string());
                        }
                    }
                }
            }
        }
    }

    locations
}

fn get_common_paths() -> Vec<&'static str> {
    vec![
        "/usr/bin",
        "/usr/local/bin",
        "/opt",
        "/usr/share",
        "/usr/local/share",
        "/Applications",           // macOS
        "C:\\Program Files",       // Windows
        "C:\\Program Files (x86)", // Windows
    ]
}

fn check_language_locations(package: &str, output: &Output) {
    if let Ok(python_output) = Command::new("python3")
        .args(python_package_args(package))
        .output()
        && python_output.status.success()
        && let Ok(location) = String::from_utf8(python_output.stdout)
        && let Some(path) = location
            .lines()
            .find_map(|line| line.strip_prefix("Location:"))
            .map(str::trim)
            .filter(|path| !path.is_empty())
    {
        output.info(&text_with(
            "commands.where_pkg.python_location",
            &[("path", path)],
        ));
    }

    // Check npm packages
    if let Ok(npm_output) = Command::new("npm").args(["list", "-g", package]).output()
        && npm_output.status.success()
    {
        let output_str = String::from_utf8_lossy(&npm_output.stdout);
        if !output_str.contains("(empty)") && output_str.contains(package) {
            output.info(&text_with(
                "commands.where_pkg.npm_package",
                &[("package", package)],
            ));
        }
    }

    // Check Ruby gems
    if let Ok(gem_output) = Command::new("gem").args(["which", package]).output()
        && gem_output.status.success()
        && let Ok(location) = String::from_utf8(gem_output.stdout)
    {
        let trimmed = location.trim();
        if !trimmed.is_empty() {
            output.info(&text_with(
                "commands.where_pkg.ruby_gem",
                &[("path", trimmed)],
            ));
        }
    }
}

fn python_package_args(package: &str) -> Vec<String> {
    vec![
        "-m".to_owned(),
        "pip".to_owned(),
        "show".to_owned(),
        "--".to_owned(),
        package.to_owned(),
    ]
}

#[cfg(test)]
mod tests {
    use super::python_package_args;

    #[test]
    fn python_package_name_is_passed_as_data_to_pip() {
        let package = "demo;print(__import__('os').system('id'))";
        let arguments = python_package_args(package);

        assert_eq!(&arguments[..4], ["-m", "pip", "show", "--"]);
        assert_eq!(arguments[4], package);
        assert!(!arguments.iter().any(|argument| argument == "-c"));
    }
}
