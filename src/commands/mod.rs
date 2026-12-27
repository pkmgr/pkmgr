use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::core::config::Config;
use crate::core::ui_mode::UiMode;
use crate::ui::output::{Output, OutputFormat};

pub mod about;
pub mod binary;
pub mod cache;
pub mod config;
pub mod doctor;
pub mod info;
pub mod install;
pub mod iso;
pub mod language;
pub mod list;
pub mod profile;
pub mod recovery;
pub mod remove;
pub mod repos;
pub mod scope;
pub mod search;
pub mod shell;
pub mod tools;
pub mod update;
pub mod usb;
pub mod whatis;
pub mod where_pkg;

fn parse_color_argument(value: &str) -> std::result::Result<String, String> {
    let normalized = value.trim();
    if normalized.eq_ignore_ascii_case("auto") {
        return Ok("auto".to_owned());
    }
    match crate::core::boolean::parse(normalized) {
        Some(true) => Ok("on".to_owned()),
        Some(false) => Ok("off".to_owned()),
        None => Err(format!(
            "invalid color value `{value}`; expected auto or a boolean word"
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

    match command {
        Commands::About => about::execute_about(&output),
        Commands::Install { packages } => install::execute(packages, &cli, &config, &output).await,
        Commands::Remove { packages } => remove::execute(packages, &cli, &config, &output).await,
        Commands::Update { packages } => update::execute(packages, &cli, &config, &output).await,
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
                        output.error("❌ Branch name required. Valid: stable, beta, daily");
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
    }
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
