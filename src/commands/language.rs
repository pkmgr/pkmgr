use crate::commands::Cli;
use crate::core::config::Config;
use crate::core::process::Command;
use crate::languages::{installer::LanguageInstaller, resolver::VersionResolver};
use crate::ui::output::Output;
use anyhow::{Context, Result, bail};
use clap::Subcommand;
use std::process::Output as ProcessOutput;

#[derive(Debug, Subcommand, Clone)]
pub enum PackageCommands {
    /// Install packages with the language ecosystem's package manager
    Install { packages: Vec<String> },
    /// Search the ecosystem registry
    Search { query: String },
    /// Show package metadata from the ecosystem registry
    Info { package: String },
}

#[derive(Debug, Subcommand, Clone)]
pub enum RemovablePackageCommands {
    /// Install packages with the language ecosystem's package manager
    Install { packages: Vec<String> },
    /// Remove packages with the language ecosystem's package manager
    Remove { packages: Vec<String> },
    /// Search the ecosystem registry
    Search { query: String },
    /// Show package metadata from the ecosystem registry
    Info { package: String },
}

#[derive(Debug)]
enum PackageOperation {
    Install(Vec<String>),
    Remove(Vec<String>),
    Search(String),
    Info(String),
}

impl From<PackageCommands> for PackageOperation {
    fn from(command: PackageCommands) -> Self {
        match command {
            PackageCommands::Install { packages } => Self::Install(packages),
            PackageCommands::Search { query } => Self::Search(query),
            PackageCommands::Info { package } => Self::Info(package),
        }
    }
}

impl From<RemovablePackageCommands> for PackageOperation {
    fn from(command: RemovablePackageCommands) -> Self {
        match command {
            RemovablePackageCommands::Install { packages } => Self::Install(packages),
            RemovablePackageCommands::Remove { packages } => Self::Remove(packages),
            RemovablePackageCommands::Search { query } => Self::Search(query),
            RemovablePackageCommands::Info { package } => Self::Info(package),
        }
    }
}

macro_rules! runtime_commands {
    ($name:ident, $version_or_package:ident, $packages_enum:ident) => {
        #[derive(Debug, Subcommand, Clone)]
        pub enum $name {
            /// Install a runtime version or a language package
            Install { $version_or_package: String },
            /// Select an installed runtime version for this user
            Use { version: String },
            /// List runtime versions installed by pkmgr
            List,
            /// Remove an inactive runtime version installed by pkmgr
            Remove { version: String },
            /// Show the selected runtime version
            Current,
            /// Run a package-manager operation for this language
            #[command(subcommand)]
            Packages($packages_enum),
            /// Show package metadata from the language registry
            Info { package: String },
            /// Search the language registry
            Search { query: String },
        }
    };
}

// The public enums retain distinct names because the root CLI registers them
// as separate subcommands. Package operations share one argument model.
runtime_commands!(NodeCommands, version_or_package, RemovablePackageCommands);
runtime_commands!(PythonCommands, version_or_package, RemovablePackageCommands);
runtime_commands!(GoCommands, version, PackageCommands);
runtime_commands!(RustCommands, version, RemovablePackageCommands);
runtime_commands!(RubyCommands, version_or_package, RemovablePackageCommands);
runtime_commands!(PhpCommands, version, RemovablePackageCommands);
#[derive(Debug, Subcommand, Clone)]
pub enum JavaCommands {
    /// Install a Java runtime version
    Install { version: String },
    /// Select an installed Java runtime version for this user
    Use { version: String },
    /// List Java runtime versions installed by pkmgr
    List,
    /// Remove an inactive Java runtime version installed by pkmgr
    Remove { version: String },
    /// Show the selected Java runtime version
    Current,
}
runtime_commands!(DotnetCommands, version, RemovablePackageCommands);
runtime_commands!(PerlCommands, version, PackageCommands);
runtime_commands!(LuaCommands, version, RemovablePackageCommands);

#[derive(Debug)]
enum Action {
    Install(String),
    Use(String),
    List,
    Remove(String),
    Current,
    Packages(PackageOperation),
    Info(String),
    Search(String),
}

macro_rules! executor {
    ($fn_name:ident, $enum_name:ident, $language:literal, $version_field:ident) => {
        pub async fn $fn_name(
            cmd: $enum_name,
            cli: &Cli,
            config: &Config,
            output: &Output,
        ) -> Result<()> {
            let action = match cmd {
                $enum_name::Install { $version_field } => Action::Install($version_field),
                $enum_name::Use { version } => Action::Use(version),
                $enum_name::List => Action::List,
                $enum_name::Remove { version } => Action::Remove(version),
                $enum_name::Current => Action::Current,
                $enum_name::Packages(command) => Action::Packages(command.into()),
                $enum_name::Info { package } => Action::Info(package),
                $enum_name::Search { query } => Action::Search(query),
            };
            execute_runtime($language, action, cli, config, output).await
        }
    };
}

executor!(execute_node, NodeCommands, "node", version_or_package);
executor!(execute_python, PythonCommands, "python", version_or_package);
executor!(execute_go, GoCommands, "go", version);
executor!(execute_rust, RustCommands, "rust", version);
executor!(execute_ruby, RubyCommands, "ruby", version_or_package);
executor!(execute_php, PhpCommands, "php", version);
pub async fn execute_java(
    cmd: JavaCommands,
    cli: &Cli,
    config: &Config,
    output: &Output,
) -> Result<()> {
    let action = match cmd {
        JavaCommands::Install { version } => Action::Install(version),
        JavaCommands::Use { version } => Action::Use(version),
        JavaCommands::List => Action::List,
        JavaCommands::Remove { version } => Action::Remove(version),
        JavaCommands::Current => Action::Current,
    };
    execute_runtime("java", action, cli, config, output).await
}
executor!(execute_dotnet, DotnetCommands, "dotnet", version);
executor!(execute_perl, PerlCommands, "perl", version);
executor!(execute_lua, LuaCommands, "lua", version);

async fn execute_runtime(
    language: &str,
    action: Action,
    cli: &Cli,
    config: &Config,
    output: &Output,
) -> Result<()> {
    match action {
        Action::Install(argument) if looks_like_version(&argument) => {
            install_runtime(language, &argument, config, output).await
        }
        Action::Install(package) => {
            package_operation(
                language,
                PackageOperation::Install(vec![package]),
                config,
                output,
            )
            .await
        }
        Action::Use(version) => {
            let installer = LanguageInstaller::new(language.to_owned(), output.clone(), config)?;
            installer.use_version(&version).await
        }
        Action::List => {
            let installer = LanguageInstaller::new(language.to_owned(), output.clone(), config)?;
            let versions = installer.list_installed_versions().await?;
            if versions.is_empty() {
                output.info(&crate::common::i18n::text_with(
                    "commands.language.no_versions",
                    &[("language", language)],
                ));
            } else {
                output.print_list(&versions);
            }
            Ok(())
        }
        Action::Remove(version) => {
            let installer = LanguageInstaller::new(language.to_owned(), output.clone(), config)?;
            installer.remove_version(&version).await
        }
        Action::Current => {
            let resolved = VersionResolver::new(language.to_owned())
                .resolve_version(cli.version.clone())
                .await?;
            output.info(&crate::common::i18n::text_with(
                "commands.language.current_version",
                &[
                    ("language", language),
                    ("version", &resolved.version),
                    ("description", &resolved.description),
                ],
            ));
            Ok(())
        }
        Action::Packages(command) => package_operation(language, command, config, output).await,
        Action::Info(package) => {
            package_operation(language, PackageOperation::Info(package), config, output).await
        }
        Action::Search(query) => {
            package_operation(language, PackageOperation::Search(query), config, output).await
        }
    }
}

async fn install_runtime(
    language: &str,
    version: &str,
    config: &Config,
    output: &Output,
) -> Result<()> {
    LanguageInstaller::new(language.to_owned(), output.clone(), config)?
        .install_version(version)
        .await?;
    Ok(())
}

async fn package_operation(
    language: &str,
    operation: PackageOperation,
    config: &Config,
    output: &Output,
) -> Result<()> {
    let (program, args, unavailable) = package_command(language, operation)?;
    run_captured(program, &args, config, output, unavailable).await
}

fn package_command(
    language: &str,
    operation: PackageOperation,
) -> Result<(&'static str, Vec<String>, &'static str)> {
    let missing = match language {
        "python" => "Python and pip are required for Python package operations",
        "node" => "Node.js and npm are required for Node package operations",
        "ruby" => "Ruby and RubyGems are required for Ruby package operations",
        "rust" => "Rust and Cargo are required for Rust package operations",
        "go" => "Go is required for Go package operations",
        "php" => "Composer is required for PHP package operations",
        "java" => "Java has no standard package registry CLI; use Maven or Gradle in the project",
        "dotnet" => ".NET SDK is required for .NET package operations",
        "perl" => "Perl and cpanm are required for Perl package operations",
        "lua" => "LuaRocks is required for Lua package operations",
        _ => "Unsupported language package ecosystem",
    };
    let (_program, args) = match (language, operation) {
        ("python", PackageOperation::Install(packages)) => {
            let mut args = vec!["-m".into(), "pip".into(), "install".into()];
            if std::env::var_os("VIRTUAL_ENV").is_none() {
                args.push("--user".into());
            }
            args.extend(packages);
            ("python3", args)
        }
        ("python", PackageOperation::Remove(packages)) => (
            "python3",
            prefixed(["-m", "pip", "uninstall", "-y"], packages),
        ),
        ("python", PackageOperation::Search(query)) => (
            "python3",
            vec![
                "-m".into(),
                "pip".into(),
                "index".into(),
                "versions".into(),
                query,
            ],
        ),
        ("python", PackageOperation::Info(package)) => (
            "python3",
            vec!["-m".into(), "pip".into(), "show".into(), package],
        ),
        ("node", PackageOperation::Install(packages)) => {
            ("npm", prefixed(["install", "--global"], packages))
        }
        ("node", PackageOperation::Remove(packages)) => {
            ("npm", prefixed(["uninstall", "--global"], packages))
        }
        ("node", PackageOperation::Search(query)) => ("npm", vec!["search".into(), query]),
        ("node", PackageOperation::Info(package)) => ("npm", vec!["view".into(), package]),
        ("ruby", PackageOperation::Install(packages)) => {
            ("gem", prefixed(["install", "--user-install"], packages))
        }
        ("ruby", PackageOperation::Remove(packages)) => (
            "gem",
            prefixed(["uninstall", "--executables", "--all"], packages),
        ),
        ("ruby", PackageOperation::Search(query)) => {
            ("gem", vec!["search".into(), "--remote".into(), query])
        }
        ("ruby", PackageOperation::Info(package)) => ("gem", vec!["info".into(), package]),
        ("rust", PackageOperation::Install(packages)) => ("cargo", prefixed(["install"], packages)),
        ("rust", PackageOperation::Remove(packages)) => {
            ("cargo", prefixed(["uninstall"], packages))
        }
        ("rust", PackageOperation::Search(query)) => ("cargo", vec!["search".into(), query]),
        ("rust", PackageOperation::Info(package)) => ("cargo", vec!["info".into(), package]),
        ("go", PackageOperation::Install(packages)) => ("go", go_packages(packages)?),
        ("go", PackageOperation::Search(query)) => (
            "go",
            vec!["list".into(), "-m".into(), "-versions".into(), query],
        ),
        ("go", PackageOperation::Info(package)) => (
            "go",
            vec!["list".into(), "-m".into(), "-json".into(), package],
        ),
        ("php", PackageOperation::Install(packages)) => {
            ("composer", prefixed(["global", "require"], packages))
        }
        ("php", PackageOperation::Remove(packages)) => {
            ("composer", prefixed(["global", "remove"], packages))
        }
        ("php", PackageOperation::Search(query)) => ("composer", vec!["search".into(), query]),
        ("php", PackageOperation::Info(package)) => ("composer", vec!["show".into(), package]),
        ("java", _) => bail!(
            "{}",
            crate::common::i18n::text_with(
                "commands.language.ecosystem_unavailable",
                &[("ecosystem", missing)]
            )
        ),
        ("dotnet", PackageOperation::Install(packages)) => (
            "dotnet",
            prefixed(["tool", "install", "--global"], packages),
        ),
        ("dotnet", PackageOperation::Remove(packages)) => (
            "dotnet",
            prefixed(["tool", "uninstall", "--global"], packages),
        ),
        ("dotnet", PackageOperation::Search(query)) => {
            ("dotnet", vec!["tool".into(), "search".into(), query])
        }
        ("dotnet", PackageOperation::Info(package)) => {
            ("dotnet", vec!["tool".into(), "search".into(), package])
        }
        ("perl", PackageOperation::Install(packages)) => {
            ("cpanm", prefixed(["--local-lib-contained"], packages))
        }
        ("perl", PackageOperation::Search(query)) => ("cpanm", vec!["--info".into(), query]),
        ("perl", PackageOperation::Info(package)) => ("cpanm", vec!["--info".into(), package]),
        ("lua", PackageOperation::Install(packages)) => {
            ("luarocks", prefixed(["install", "--local"], packages))
        }
        ("lua", PackageOperation::Remove(packages)) => {
            ("luarocks", prefixed(["remove", "--local"], packages))
        }
        ("lua", PackageOperation::Search(query)) => ("luarocks", vec!["search".into(), query]),
        ("lua", PackageOperation::Info(package)) => ("luarocks", vec!["show".into(), package]),
        (_, _) => bail!(
            "{}",
            crate::common::i18n::text_with(
                "commands.language.unsupported_ecosystem",
                &[("language", language)]
            )
        ),
    };
    // Network and package-manager state are owned by the corresponding ecosystem tool.
    Ok((
        match language {
            "python" => "python3",
            "node" => "npm",
            "ruby" => "gem",
            "rust" => "cargo",
            "go" => "go",
            "php" => "composer",
            "dotnet" => "dotnet",
            "perl" => "cpanm",
            "lua" => "luarocks",
            _ => unreachable!(),
        },
        args,
        missing,
    ))
}

fn prefixed<const N: usize>(prefix: [&str; N], values: Vec<String>) -> Vec<String> {
    prefix
        .into_iter()
        .map(str::to_owned)
        .chain(values)
        .collect()
}

fn go_packages(packages: Vec<String>) -> Result<Vec<String>> {
    if packages.len() != 1 {
        bail!(
            "{}",
            crate::common::i18n::text("commands.language.go_single_package")
        );
    }
    let package = packages.into_iter().next().unwrap_or_default();
    let module = if package.contains('@') {
        package
    } else {
        format!("{package}@latest")
    };
    Ok(vec!["install".into(), module])
}

async fn run_captured(
    program: &str,
    args: &[String],
    config: &Config,
    output: &Output,
    unavailable: &str,
) -> Result<()> {
    let mut command = Command::new(program);
    command.args(args);
    if program == "npm" {
        command.env(
            "NPM_CONFIG_PREFIX",
            config.get_data_dir()?.join("language-packages/node"),
        );
    }
    command
        .env("NO_COLOR", "1")
        .env("CLICOLOR", "0")
        .env("FORCE_COLOR", "0");
    let result = command.output().await.with_context(|| {
        crate::common::i18n::text_with(
            "commands.language.runtime_missing",
            &[("message", unavailable), ("program", program)],
        )
    })?;
    if !result.status.success() {
        let detail = String::from_utf8_lossy(&result.stderr).trim().to_owned();
        bail!(
            "{} exited with {}{}",
            program,
            result.status,
            if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            }
        );
    }
    render_tool_output(&result, output);
    Ok(())
}

fn render_tool_output(result: &ProcessOutput, output: &Output) {
    for line in String::from_utf8_lossy(&result.stdout).lines() {
        output.print(line);
    }
    for line in String::from_utf8_lossy(&result.stderr).lines() {
        output.warn(line);
    }
}

fn looks_like_version(value: &str) -> bool {
    let version = value.strip_prefix('v').unwrap_or(value);
    let numeric_core = version.split(['-', '+']).next().unwrap_or_default();
    numeric_core.contains('.')
        && numeric_core.split('.').all(|component| {
            !component.is_empty()
                && component
                    .chars()
                    .all(|character| character.is_ascii_digit())
        })
        && version.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '+' | '_')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecosystem_adapters_use_argv_without_shell_interpolation() {
        let (_, python, _) =
            package_command("python", PackageOperation::Install(vec!["demo".into()])).unwrap();
        assert_eq!(python, ["-m", "pip", "install", "--user", "demo"]);
        let (_, node, _) =
            package_command("node", PackageOperation::Remove(vec!["demo".into()])).unwrap();
        assert_eq!(node, ["uninstall", "--global", "demo"]);
        let (_, go, _) = package_command(
            "go",
            PackageOperation::Install(vec!["example.invalid/tool".into()]),
        )
        .unwrap();
        assert_eq!(go, ["install", "example.invalid/tool@latest"]);
        let (_, lua, _) = package_command("lua", PackageOperation::Search("rocks".into())).unwrap();
        assert_eq!(lua, ["search", "rocks"]);
    }

    #[test]
    fn version_detection_does_not_treat_package_names_as_runtimes() {
        assert!(looks_like_version("3.12.1"));
        assert!(looks_like_version("v20.10.0"));
        assert!(looks_like_version("20.10.0-rc.1"));
        assert!(!looks_like_version("flask"));
        assert!(!looks_like_version("../3.12"));
    }
}
