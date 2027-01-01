use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::core::config::Config;
use crate::core::ui_mode::UiMode;
use crate::ui::output::{Output, OutputFormat};

pub mod about;
pub mod binary;
pub mod cache;
pub mod capabilities;
pub mod config;
pub mod doctor;
pub mod history;
pub mod info;
pub mod install;
pub mod iso;
pub mod language;
pub mod list;
pub mod profile;
pub mod recovery;
pub mod remove;
pub mod repos;
pub mod restore;
pub mod scope;
pub mod search;
pub mod shell;
pub mod tools;
pub mod update;
pub mod usb;
pub mod whatis;
pub mod where_pkg;
pub mod why;

pub fn localize_help(command: &mut clap::Command, key_path: &str) {
    let mut localized = command.clone();
    if localized.get_about().is_some() {
        let key = format!("{key_path}.about");
        localized = localized.about(crate::common::i18n::text(&key));
    }
    if localized.get_long_about().is_some() {
        let key = format!("{key_path}.long_about");
        localized = localized.long_about(crate::common::i18n::text(&key));
    }
    if localized.get_before_help().is_some() {
        let key = format!("{key_path}.before_help");
        localized = localized.before_help(crate::common::i18n::text(&key));
    }
    if localized.get_after_help().is_some() {
        let key = format!("{key_path}.after_help");
        localized = localized.after_help(crate::common::i18n::text(&key));
    }

    let arguments_heading = crate::common::i18n::text_static("cli.help.arguments_heading");
    let options_heading = crate::common::i18n::text_static("cli.help.options_heading");
    localized = localized.mut_args(|argument| {
        if argument.is_positional() {
            argument.help_heading(arguments_heading)
        } else {
            argument.help_heading(options_heading)
        }
    });
    localized = localized.subcommand_help_heading(crate::common::i18n::text_static(
        "cli.help.commands_heading",
    ));
    let template = format!(
        "{{before-help}}{{name}} {{version}}\n{{author-with-newline}}{{about-with-newline}}{} {{usage}}\n\n{{all-args}}{{after-help}}",
        crate::common::i18n::text("cli.help.usage_heading")
    );
    let mut completed = localized.help_template(template);
    std::mem::swap(command, &mut completed);

    for subcommand in command.get_subcommands_mut() {
        let subcommand_name = subcommand.get_name().replace('-', "_");
        localize_help(
            subcommand,
            &format!("{key_path}.commands.{subcommand_name}"),
        );
    }
}

pub fn localize_parse_error(error: &clap::Error, fallback_usage: &str) -> String {
    use clap::error::{ContextKind, ContextValue, ErrorKind};

    let context = |kind| {
        error.get(kind).map(|value| match value {
            ContextValue::String(value) => value.clone(),
            ContextValue::Strings(values) => values.join(", "),
            ContextValue::Number(value) => value.to_string(),
            value => value.to_string(),
        })
    };
    let text = crate::common::i18n::text;
    let text_with = crate::common::i18n::text_with;
    let message = match error.kind() {
        ErrorKind::ArgumentConflict => text_with(
            "cli.errors.parse.argument_conflict",
            &[
                (
                    "argument",
                    context(ContextKind::InvalidArg).as_deref().unwrap_or(""),
                ),
                (
                    "prior",
                    context(ContextKind::PriorArg).as_deref().unwrap_or(""),
                ),
            ],
        ),
        ErrorKind::NoEquals => text_with(
            "cli.errors.parse.no_equals",
            &[(
                "argument",
                context(ContextKind::InvalidArg).as_deref().unwrap_or(""),
            )],
        ),
        ErrorKind::InvalidValue => {
            let argument = context(ContextKind::InvalidArg).unwrap_or_default();
            let value = context(ContextKind::InvalidValue).unwrap_or_default();
            let base = if value.is_empty() {
                text_with(
                    "cli.errors.parse.invalid_value_required",
                    &[("argument", &argument)],
                )
            } else {
                text_with(
                    "cli.errors.parse.invalid_value",
                    &[("value", &value), ("argument", &argument)],
                )
            };
            context(ContextKind::ValidValue)
                .filter(|values| !values.is_empty())
                .map_or(base.clone(), |values| {
                    format!(
                        "{base}\n{}",
                        text_with("cli.errors.parse.valid_values", &[("values", &values)])
                    )
                })
        }
        ErrorKind::InvalidSubcommand => text_with(
            "cli.errors.parse.invalid_subcommand",
            &[(
                "subcommand",
                context(ContextKind::InvalidSubcommand)
                    .as_deref()
                    .unwrap_or(""),
            )],
        ),
        ErrorKind::MissingRequiredArgument => text_with(
            "cli.errors.parse.missing_required",
            &[(
                "arguments",
                context(ContextKind::InvalidArg).as_deref().unwrap_or(""),
            )],
        ),
        ErrorKind::MissingSubcommand => text_with(
            "cli.errors.parse.missing_subcommand",
            &[(
                "command",
                context(ContextKind::InvalidSubcommand)
                    .as_deref()
                    .unwrap_or(""),
            )],
        ),
        ErrorKind::TooManyValues => text_with(
            "cli.errors.parse.too_many_values",
            &[
                (
                    "value",
                    context(ContextKind::InvalidValue).as_deref().unwrap_or(""),
                ),
                (
                    "argument",
                    context(ContextKind::InvalidArg).as_deref().unwrap_or(""),
                ),
            ],
        ),
        ErrorKind::TooFewValues => text_with(
            "cli.errors.parse.too_few_values",
            &[
                (
                    "minimum",
                    context(ContextKind::MinValues).as_deref().unwrap_or(""),
                ),
                (
                    "argument",
                    context(ContextKind::InvalidArg).as_deref().unwrap_or(""),
                ),
                (
                    "actual",
                    context(ContextKind::ActualNumValues)
                        .as_deref()
                        .unwrap_or(""),
                ),
            ],
        ),
        ErrorKind::WrongNumberOfValues => text_with(
            "cli.errors.parse.wrong_value_count",
            &[
                (
                    "expected",
                    context(ContextKind::ExpectedNumValues)
                        .as_deref()
                        .unwrap_or(""),
                ),
                (
                    "argument",
                    context(ContextKind::InvalidArg).as_deref().unwrap_or(""),
                ),
                (
                    "actual",
                    context(ContextKind::ActualNumValues)
                        .as_deref()
                        .unwrap_or(""),
                ),
            ],
        ),
        ErrorKind::ValueValidation => text_with(
            "cli.errors.parse.value_validation",
            &[
                (
                    "value",
                    context(ContextKind::InvalidValue).as_deref().unwrap_or(""),
                ),
                (
                    "argument",
                    context(ContextKind::InvalidArg).as_deref().unwrap_or(""),
                ),
            ],
        ),
        ErrorKind::UnknownArgument => text_with(
            "cli.errors.parse.unknown_argument",
            &[(
                "argument",
                context(ContextKind::InvalidArg).as_deref().unwrap_or(""),
            )],
        ),
        ErrorKind::InvalidUtf8 => text("cli.errors.parse.invalid_utf8"),
        ErrorKind::DisplayHelp
        | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
        | ErrorKind::DisplayVersion
        | ErrorKind::Io
        | ErrorKind::Format => text("cli.errors.parse.generic"),
        _ => text("cli.errors.parse.generic"),
    };
    let usage = context(ContextKind::Usage).unwrap_or_else(|| fallback_usage.to_string());
    text_with(
        "cli.errors.parse.with_usage",
        &[
            ("message", &message),
            (
                "usage_heading",
                &crate::common::i18n::text("cli.help.usage_heading"),
            ),
            ("usage", &usage),
        ],
    )
}

#[cfg(test)]
mod localization_tests {
    use super::Cli;
    use clap::CommandFactory;

    #[test]
    fn every_clap_help_key_is_present_in_all_locales() {
        let mut command = Cli::command();
        let mut keys = Vec::new();
        collect_help_keys(&mut command, "cli", &mut keys);

        let missing = keys
            .iter()
            .filter(|key| !crate::common::i18n::has_catalog_key("en", key))
            .cloned()
            .collect::<Vec<_>>();
        assert!(
            missing.is_empty(),
            "missing English help catalog keys: {missing:#?}"
        );
        crate::common::i18n::validate_catalogs()
            .unwrap_or_else(|error| panic!("locale catalog validation failed: {error}"));
        for language in crate::common::i18n::available_languages() {
            for key in [
                "cli.help.usage_heading",
                "cli.help.commands_heading",
                "cli.help.arguments_heading",
                "cli.help.options_heading",
                "cli.errors.parse.argument_conflict",
                "cli.errors.parse.no_equals",
                "cli.errors.parse.invalid_value_required",
                "cli.errors.parse.invalid_value",
                "cli.errors.parse.valid_values",
                "cli.errors.parse.invalid_subcommand",
                "cli.errors.parse.missing_required",
                "cli.errors.parse.missing_subcommand",
                "cli.errors.parse.too_many_values",
                "cli.errors.parse.too_few_values",
                "cli.errors.parse.wrong_value_count",
                "cli.errors.parse.value_validation",
                "cli.errors.parse.unknown_argument",
                "cli.errors.parse.invalid_utf8",
                "cli.errors.parse.generic",
                "cli.errors.parse.with_usage",
            ] {
                assert!(
                    !crate::common::i18n::text_for(language, key).is_empty(),
                    "help heading key is empty for {language}: {key}"
                );
            }
        }
    }

    fn collect_help_keys(command: &mut clap::Command, path: &str, keys: &mut Vec<String>) {
        if command.get_about().is_some() {
            keys.push(format!("{path}.about"));
        }
        if command.get_long_about().is_some() {
            keys.push(format!("{path}.long_about"));
        }
        if command.get_before_help().is_some() {
            keys.push(format!("{path}.before_help"));
        }
        if command.get_after_help().is_some() {
            keys.push(format!("{path}.after_help"));
        }
        for argument in command.get_arguments() {
            let id = argument.get_id().to_string().replace('-', "_");
            if argument.get_help().is_some() {
                keys.push(format!("{path}.arguments.{id}.help"));
            }
            if argument.get_long_help().is_some() {
                keys.push(format!("{path}.arguments.{id}.long_help"));
            }
        }
        for subcommand in command.get_subcommands_mut() {
            let name = subcommand.get_name().replace('-', "_");
            collect_help_keys(subcommand, &format!("{path}.commands.{name}"), keys);
        }
    }
}

fn parse_color_argument(value: &str) -> std::result::Result<String, String> {
    let normalized = value.trim();
    if normalized.eq_ignore_ascii_case("auto") {
        return Ok("auto".to_owned());
    }
    match crate::core::boolean::parse(normalized) {
        Some(true) => Ok("on".to_owned()),
        Some(false) => Ok("off".to_owned()),
        None => Err(crate::common::i18n::text_with(
            "cli.errors.invalid_color",
            &[("value", value)],
        )),
    }
}

#[derive(clap::ValueEnum, Clone)]
pub enum SelfUpdateCommand {
    /// Check for updates without installing
    Check,
    /// Download and install update
    Yes,
    /// Set update branch (stable, beta, daily)
    Branch,
}

#[derive(Parser)]
#[command(
    name = "pkmgr",
    disable_version_flag = true,
    version = env!("APP_VERSION"),
    about = "CasjaysDev Package Manager - Universal package manager with one consistent interface",
    author = "Jason Hempstead <jason@casjaysdev.pro>",
    after_help = "Exit codes:\n  0  Success\n  1  General or runtime failure\n  2  Usage error\n  65 Invalid input data\n  66 Input or resource not found\n  69 Required service or capability unavailable\n  74 I/O error\n  75 Temporary failure\n  77 Permission denied or authentication failed\n  78 Invalid configuration",
    long_about = "A universal package manager that provides one consistent interface across all package sources.
Smart wrapper around existing tools - never reinvent, always enhance.
Single static binary with zero dependencies."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    #[arg(
        short = 'v',
        long = "version",
        action = clap::ArgAction::Version
    )]
    pub show_version: Option<bool>,

    /// Force override safety checks and confirmations
    #[arg(long, global = true)]
    pub force: bool,

    /// Minimal output only
    #[arg(short, long, global = true)]
    pub quiet: bool,

    /// Detailed operation output
    #[arg(long, global = true)]
    pub verbose: bool,

    /// Enable debug output
    #[arg(long, global = true)]
    pub debug: bool,

    /// Print license and third-party attribution information
    #[arg(long = "licenses", alias = "credits", global = true)]
    pub licenses: bool,

    /// ANSI output: auto, on, or off
    #[arg(
        long,
        global = true,
        num_args = 0..=1,
        default_missing_value = "auto",
        value_parser = parse_color_argument
    )]
    pub color: Option<String>,

    /// Select table, JSON, or plain output
    #[arg(long, global = true, value_enum)]
    pub format: Option<OutputFormat>,

    /// Select the interface mode
    #[arg(long, global = true, value_enum)]
    pub ui: Option<UiMode>,

    /// Print shell completion code or an rc-file initialization command
    #[arg(
        long = "shell",
        global = true,
        num_args = 1..=2,
        value_names = ["ACTION", "SHELL"],
        add = crate::shell::completion::shell_argument_completer()
    )]
    pub shell_flag: Option<Vec<String>>,

    /// Auto-confirm all prompts
    #[arg(short, long, global = true)]
    pub yes: bool,

    /// Show what would happen without executing
    #[arg(long, global = true)]
    pub dry_run: bool,

    /// Show underlying native commands that would be executed
    #[arg(long, global = true)]
    pub explain: bool,

    /// Use specific configuration profile
    #[arg(long, global = true)]
    pub profile: Option<String>,

    /// Specify target architecture
    #[arg(long, global = true)]
    pub arch: Option<String>,

    /// Specify target version
    #[arg(id = "target_version", long = "target-version", global = true)]
    pub version: Option<String>,

    /// Force system-wide installation
    #[arg(long, global = true, conflicts_with = "user")]
    pub global: bool,

    /// Force user-space installation
    #[arg(long, global = true, conflicts_with = "global")]
    pub user: bool,
}

#[derive(Subcommand, Clone)]
pub enum Commands {
    /// Show application information and the interactive licenses screen
    About,

    /// Install packages via system package manager
    #[command(alias = "i")]
    Install {
        /// Package name(s) to install
        packages: Vec<String>,
    },

    /// Remove packages completely with cleanup
    #[command(alias = "rm", alias = "r")]
    Remove {
        /// Package name(s) to remove
        packages: Vec<String>,
    },

    /// Update packages (all if no target specified)
    #[command(alias = "u", alias = "up")]
    Update {
        /// Package name(s) to update, or "all" for everything
        packages: Option<Vec<String>>,
    },

    /// Search package snapshots or compare two snapshots
    History {
        /// Search package names, versions, managers, sources, and operations
        query: Option<String>,
        /// Limit results to a package name
        #[arg(long)]
        package: Option<String>,
        /// Limit results to a manager or source
        #[arg(long)]
        source: Option<String>,
        /// Include snapshots at or after this timestamp
        #[arg(long)]
        since: Option<String>,
        /// Include snapshots at or before this timestamp
        #[arg(long)]
        until: Option<String>,
        #[command(subcommand)]
        action: Option<history::HistoryAction>,
    },

    /// Restore package state from a recorded snapshot
    Restore {
        /// Snapshot ordinal or timestamp; defaults to the newest snapshot
        snapshot: Option<String>,
        /// Restore only the named package; may be repeated
        #[arg(long = "package", action = clap::ArgAction::Append)]
        packages: Vec<String>,
    },

    /// Explain why a package is installed
    Why {
        /// Package name
        package: String,
        /// Show installed packages that depend on this package
        #[arg(
            long,
            num_args = 0..=1,
            default_missing_value = "true",
            default_value = "false",
            value_parser = parse_boolean_argument
        )]
        reverse: bool,
    },

    /// Show package operations supported by this platform and installed managers
    Capabilities,

    /// Search system package manager
    #[command(alias = "s")]
    Search {
        /// Search query
        query: String,
    },

    /// List packages
    #[command(alias = "ls")]
    List {
        /// List type: installed, available
        #[arg(value_enum)]
        list_type: Option<list::ListType>,
    },

    /// Show detailed package information
    Info {
        /// Package name
        package: String,
    },

    /// Show installation location/path
    Where {
        /// Package name
        package: String,
    },

    /// Show package description
    Whatis {
        /// Package name
        package: String,
    },

    /// Fix broken dependencies and installations
    Fix {
        /// Automatically apply safe fixes without prompting
        #[arg(long)]
        auto: bool,
        /// Show what would be fixed without making changes
        #[arg(long)]
        dry_run: bool,
        /// Analyze the last error from command output
        #[arg(long)]
        last_error: bool,
    },

    /// Language version management
    #[command(subcommand)]
    Node(language::NodeCommands),
    #[command(subcommand)]
    Python(language::PythonCommands),
    #[command(subcommand)]
    Go(language::GoCommands),
    #[command(subcommand)]
    Rust(language::RustCommands),
    #[command(subcommand)]
    Ruby(language::RubyCommands),
    #[command(subcommand)]
    Php(language::PhpCommands),
    #[command(subcommand)]
    Java(language::JavaCommands),
    #[command(subcommand)]
    Dotnet(language::DotnetCommands),
    #[command(subcommand)]
    Perl(language::PerlCommands),
    #[command(subcommand)]
    Lua(language::LuaCommands),

    /// Binary management
    #[command(subcommand)]
    Binary(binary::BinaryCommands),

    /// ISO management
    #[command(subcommand)]
    Iso(iso::IsoCommands),

    /// USB management
    #[command(subcommand)]
    Usb(usb::UsbCommands),

    /// Repository management
    #[command(subcommand)]
    Repos(repos::ReposCommands),

    /// Profile management
    #[command(subcommand)]
    Profile(profile::ProfileCommands),

    /// Configuration management
    #[command(subcommand)]
    Config(config::ConfigCommands),

    /// Cache management
    #[command(subcommand)]
    Cache(cache::CacheCommands),

    /// Curated developer tool management
    #[command(subcommand)]
    Tools(tools::ToolsCommands),

    /// System health check
    Doctor {
        /// Full comprehensive check
        #[arg(long)]
        full: bool,
        /// Package management health only
        #[arg(long)]
        packages: bool,
        /// USB device health check
        #[arg(long)]
        usb: bool,
        /// Security status check
        #[arg(long)]
        security: bool,
        /// Auto-fix issues where possible
        #[arg(long)]
        fix: bool,
    },

    /// Shell integration
    #[command(subcommand)]
    Shell(shell::ShellCommands),

    /// Check and perform pkmgr self-updates
    #[command(name = "update-self")]
    UpdateSelf {
        /// Update command: check, yes, or branch
        #[arg(value_enum)]
        command: Option<SelfUpdateCommand>,
        /// Branch name when using branch command
        branch: Option<String>,
    },
}

pub async fn execute(cli: Cli, config: Config, output: Output) -> Result<()> {
    let command = match &cli.command {
        Some(cmd) => cmd.clone(),
        None => return Ok(()), // Should not happen due to check in main
    };

    let capture = if let Some((name, target)) = tracked_operation(&command, cli.dry_run) {
        Some(crate::history::runtime::OperationCapture::begin(&config, name, target).await?)
    } else {
        None
    };

    let result = match command {
        Commands::About => about::execute_about(&output),
        Commands::Install { packages } => install::execute(packages, &cli, &config, &output).await,
        Commands::Remove { packages } => remove::execute(packages, &cli, &config, &output).await,
        Commands::Update { packages } => update::execute(packages, &cli, &config, &output).await,
        Commands::History {
            query,
            package,
            source,
            since,
            until,
            action,
        } => history::execute(
            query, package, source, since, until, action, &config, &output,
        ),
        Commands::Restore { snapshot, packages } => {
            restore::execute(snapshot, packages, &cli, &config, &output).await
        }
        Commands::Why { package, reverse } => {
            why::execute(package, reverse, &config, &output).await
        }
        Commands::Capabilities => capabilities::execute(&output).await,
        Commands::Search { query } => search::execute(query, &cli, &config, &output).await,
        Commands::List { list_type } => list::execute(list_type, &cli, &config, &output).await,
        Commands::Info { package } => info::execute(package, &cli, &config, &output).await,
        Commands::Where { package } => where_pkg::execute(package, &cli, &config, &output).await,
        Commands::Whatis { package } => whatis::execute(package, &cli, &config, &output).await,
        Commands::Fix {
            auto,
            dry_run,
            last_error,
        } => recovery::execute(auto, dry_run, last_error, &cli, &config, &output).await,
        Commands::Node(cmd) => language::execute_node(cmd, &cli, &config, &output).await,
        Commands::Python(cmd) => language::execute_python(cmd, &cli, &config, &output).await,
        Commands::Go(cmd) => language::execute_go(cmd, &cli, &config, &output).await,
        Commands::Rust(cmd) => language::execute_rust(cmd, &cli, &config, &output).await,
        Commands::Ruby(cmd) => language::execute_ruby(cmd, &cli, &config, &output).await,
        Commands::Php(cmd) => language::execute_php(cmd, &cli, &config, &output).await,
        Commands::Java(cmd) => language::execute_java(cmd, &cli, &config, &output).await,
        Commands::Dotnet(cmd) => language::execute_dotnet(cmd, &cli, &config, &output).await,
        Commands::Perl(cmd) => language::execute_perl(cmd, &cli, &config, &output).await,
        Commands::Lua(cmd) => language::execute_lua(cmd, &cli, &config, &output).await,
        Commands::Binary(cmd) => binary::execute(cmd, &cli, &config, &output).await,
        Commands::Iso(cmd) => iso::execute(cmd, &cli, &config, &output).await,
        Commands::Usb(cmd) => usb::execute(cmd, &cli, &config, &output).await,
        Commands::Repos(cmd) => repos::execute(cmd, &cli, &config, &output).await,
        Commands::Profile(cmd) => profile::execute(cmd, &cli, &config, &output).await,
        Commands::Config(cmd) => config::execute(cmd, &cli, &config, &output).await,
        Commands::Cache(cmd) => cache::execute(cmd, &cli, &config, &output).await,
        Commands::Tools(cmd) => tools::execute(cmd, &cli, &config, &output).await,
        Commands::Doctor {
            full,
            packages,
            usb,
            security,
            fix,
        } => doctor::execute(full, packages, usb, security, fix, &cli, &config, &output).await,
        Commands::Shell(cmd) => shell::execute(cmd, &cli, &config, &output).await,
        Commands::UpdateSelf { command, branch } => {
            use crate::update::{UpdateBranch, UpdateManager};

            let version = crate::core::build_info::VERSION.to_owned();
            let manager = UpdateManager::new(version, output.clone())?;

            match command {
                Some(SelfUpdateCommand::Check) | None if branch.is_none() => {
                    // Default: check for updates
                    manager.check_for_updates().await?;
                }
                Some(SelfUpdateCommand::Yes) => {
                    // Perform update
                    manager.perform_update().await?;
                }
                Some(SelfUpdateCommand::Branch) => {
                    // Set branch
                    if let Some(branch_name) = branch {
                        let branch = UpdateBranch::parse(&branch_name)?;
                        manager.set_branch(branch)?;
                    } else {
                        output.error(&crate::common::i18n::text(
                            "commands.update_self.branch_required",
                        ));
                        std::process::exit(1);
                    }
                }
                _ => {
                    // Default to check
                    manager.check_for_updates().await?;
                }
            }
            Ok(())
        }
    };

    if let Some(capture) = capture {
        let finish_result = capture.finish(&result);
        if let Err(finish_error) = finish_result {
            return Err(match result {
                Ok(()) => finish_error,
                Err(operation_error) => operation_error.context(format!(
                    "failed to record package operation result: {finish_error}"
                )),
            });
        }
    }
    result
}

fn tracked_operation(command: &Commands, dry_run: bool) -> Option<(&'static str, Option<String>)> {
    match command {
        Commands::Install { packages } if !packages.is_empty() => {
            Some(("install", Some(packages.join(" "))))
        }
        Commands::Remove { packages } if !packages.is_empty() => {
            Some(("remove", Some(packages.join(" "))))
        }
        Commands::Update { packages } if !dry_run => {
            Some(("update", packages.as_ref().map(|items| items.join(" "))))
        }
        Commands::Profile(profile::ProfileCommands::Apply { name, .. }) => {
            Some(("profile_apply", Some(name.clone())))
        }
        Commands::Profile(profile::ProfileCommands::Sync { name }) if !dry_run => {
            Some(("profile_sync", Some(name.clone())))
        }
        Commands::Restore { snapshot, packages } if !dry_run => Some((
            "restore",
            Some(format!(
                "{}{}",
                snapshot.as_deref().unwrap_or("latest"),
                if packages.is_empty() {
                    String::new()
                } else {
                    format!(" {}", packages.join(" "))
                }
            )),
        )),
        Commands::Tools(tools::ToolsCommands::Install { names, .. }) if !names.is_empty() => {
            Some(("tool_install", Some(names.join(" "))))
        }
        Commands::Tools(tools::ToolsCommands::Update { name }) => {
            Some(("tool_update", name.clone()))
        }
        Commands::Tools(tools::ToolsCommands::Remove { name }) => {
            Some(("tool_remove", Some(name.clone())))
        }
        Commands::Binary(binary::BinaryCommands::Install { repo }) => {
            Some(("binary_install", Some(repo.clone())))
        }
        Commands::Binary(binary::BinaryCommands::Update { name }) => {
            Some(("binary_update", name.clone()))
        }
        Commands::Binary(binary::BinaryCommands::Remove { name }) => {
            Some(("binary_remove", Some(name.clone())))
        }
        _ => None,
    }
}

fn parse_boolean_argument(value: &str) -> Result<bool, String> {
    crate::core::boolean::parse(value)
        .ok_or_else(|| format!("unrecognized boolean value {value:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_flag_accepts_trimmed_boolean_words_and_auto() {
        for (value, expected) in [("  OK ", "on"), ("nOnE", "off"), ("AUTO", "auto")] {
            let cli =
                Cli::try_parse_from(["pkmgr", "--color", value]).expect("parse color boolean word");
            assert_eq!(cli.color.as_deref(), Some(expected));
        }
        assert!(Cli::try_parse_from(["pkmgr", "--color", "maybe"]).is_err());
    }

    #[test]
    fn target_version_and_clap_version_flag_have_distinct_ids() {
        let cli = Cli::try_parse_from(["pkmgr", "--target-version", "3.12"])
            .expect("parse target version");
        assert_eq!(cli.version.as_deref(), Some("3.12"));

        for flag in ["--version", "-v"] {
            let error = match Cli::try_parse_from(["pkmgr", flag]) {
                Err(error) => error,
                Ok(_) => panic!("{flag} must exit with the application version"),
            };
            assert_eq!(error.kind(), clap::error::ErrorKind::DisplayVersion);
        }
    }

    #[test]
    fn shell_flag_accepts_action_with_an_optional_shell_name() {
        for (args, expected) in [
            (vec!["pkmgr", "--shell", "init"], vec!["init"]),
            (
                vec!["pkmgr", "--shell", "completions", "fish"],
                vec!["completions", "fish"],
            ),
        ] {
            let cli = Cli::try_parse_from(args).expect("parse shell flag");
            let expected = expected.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert_eq!(cli.shell_flag.as_deref(), Some(expected.as_slice()));
        }
    }

    #[test]
    fn ui_flag_accepts_only_declared_modes() {
        for (mode, expected) in [
            ("gui", UiMode::Gui),
            ("tui", UiMode::Tui),
            ("cli", UiMode::Cli),
        ] {
            let cli = Cli::try_parse_from(["pkmgr", "--ui", mode]).expect("parse UI mode");
            assert_eq!(cli.ui, Some(expected));
        }
        assert!(Cli::try_parse_from(["pkmgr", "--ui", "unknown"]).is_err());
    }

    #[test]
    fn format_flag_accepts_declared_output_formats() {
        for (value, expected) in [
            ("table", OutputFormat::Table),
            ("json", OutputFormat::Json),
            ("plain", OutputFormat::Plain),
        ] {
            let cli =
                Cli::try_parse_from(["pkmgr", "--format", value]).expect("parse output format");
            assert_eq!(cli.format, Some(expected));
        }
        assert!(Cli::try_parse_from(["pkmgr", "--format", "xml"]).is_err());
    }
}
