// Allow common clippy warnings that are intentional in this codebase
#![allow(clippy::too_many_arguments)]
#![allow(clippy::large_enum_variant)]
#![allow(clippy::module_inception)]

use std::env;
use std::ffi::OsString;
use std::future::Future;
use std::io::IsTerminal;
use std::path::Path;

use anyhow::Result;
use clap::{CommandFactory, FromArgMatches};

use pkmgr::commands::Cli;
use pkmgr::core::config::Config;
use pkmgr::core::detector::SymlinkDetector;
use pkmgr::ui::output::Output;

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize logging and error handling
    std::panic::set_hook(Box::new(|panic_info| {
        log::error!("Fatal panic occurred");
        if cfg!(debug_assertions) {
            let details = pkmgr::core::logging::sanitize(&panic_info.to_string());
            eprintln!("error: unexpected internal failure: {details}");
        } else {
            eprintln!("error: unexpected internal failure");
        }
    }));

    let operation = tokio::spawn(run());
    let result = select_operation(operation, wait_for_shutdown_signal()).await;
    if result.is_err() {
        log::error!("Application operation failed");
    }
    result
}

async fn select_operation<S>(
    mut operation: tokio::task::JoinHandle<Result<()>>,
    signal: S,
) -> Result<()>
where
    S: Future<Output = Result<()>>,
{
    tokio::select! {
        result = &mut operation => result?,
        signal = signal => {
            if signal.is_ok() {
                pkmgr::core::shutdown::request();
            }
            operation.abort();
            let _ = operation.await;
            signal.and_then(|()| Err(anyhow::anyhow!("Operation interrupted; shutdown requested")))
        }
    }
}

async fn wait_for_shutdown_signal() -> Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        let mut sigterm = signal(SignalKind::terminate())?;
        tokio::select! {
            _ = tokio::signal::ctrl_c() => Ok(()),
            _ = sigterm.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await?;
        Ok(())
    }
}

async fn run() -> Result<()> {
    // Get the command name from argv[0] for symlink detection
    let program_name = env::args()
        .next()
        .map(|arg0| {
            Path::new(&arg0)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("pkmgr")
                .to_string()
        })
        .unwrap_or_else(|| "pkmgr".to_string());

    // Check if we were called as a language command (symlink)
    let detector = SymlinkDetector::new();
    let args: Vec<OsString> = env::args_os().collect();
    let is_universal_option = args.iter().skip(1).any(|arg| {
        matches!(
            arg.to_str(),
            Some(
                "--help"
                    | "-h"
                    | "--version"
                    | "-v"
                    | "--licenses"
                    | "--credits"
                    | "--shell"
                    | "--ui"
                    | "--format"
            )
        )
    });
    if !is_universal_option && let Some(language) = detector.detect_language(&program_name) {
        let config = Config::load().await?;
        pkmgr::core::logging::init(&config.log)?;
        let theme = pkmgr::ui::theme::Theme::from_setting(&config.defaults.theme)?;
        let output = Output::with_color_override_and_theme(
            &config.defaults.color_output,
            None,
            config.defaults.emoji_enabled,
            false,
            pkmgr::core::ui_mode::DetectedUiMode::Tui,
            theme,
        );
        // Handle language command invocation
        return pkmgr::languages::handle_language_command(language, &config, &output).await;
    }

    // Resolve shell completion requests before normal CLI parsing or runtime UI selection.
    pkmgr::shell::completion::complete_from_environment(program_name.clone());

    // Parse CLI arguments for normal pkmgr invocation
    let matches = Cli::command()
        .bin_name(program_name.clone())
        .version(pkmgr::core::build_info::VERSION)
        .get_matches_from(args);
    let cli = Cli::from_arg_matches(&matches)?;

    if let Some(shell_args) = cli.shell_flag.as_deref() {
        let detected_shell = env::var("SHELL").ok();
        match pkmgr::shell::builtin::execute(shell_args, detected_shell.as_deref()) {
            Ok(output) => {
                println!("{output}");
                return Ok(());
            }
            Err(error) => error.exit(),
        }
    }

    if cli.licenses {
        println!(
            "{} {} ({}), built {}",
            program_name,
            pkmgr::core::build_info::VERSION,
            pkmgr::core::build_info::COMMIT_ID,
            pkmgr::core::build_info::display_build_date()
        );
        if !pkmgr::core::build_info::OFFICIAL_SITE.is_empty() {
            println!("{}", pkmgr::core::build_info::OFFICIAL_SITE);
        }
        println!("{}", include_str!("../LICENSE.md"));
        return Ok(());
    }

    // If no command provided, show help
    if cli.command.is_none() {
        let mut command = Cli::command().bin_name(program_name);
        command.print_help()?;
        println!();
        return Ok(());
    }

    // Configuration is loaded only after clap has handled help and version.
    let config = Config::load().await?;
    pkmgr::core::logging::init(&config.log)?;
    let environment = [
        "APPVEYOR",
        "BUILDKITE",
        "CIRCLECI",
        "CI",
        "DISPLAY",
        "GITHUB_ACTIONS",
        "GITLAB_CI",
        "JENKINS_URL",
        "MOSH_IP",
        "MOSH_KEY",
        "NO_COLOR",
        "PKMGR_UI_MODE",
        "SSH_CLIENT",
        "SSH_CONNECTION",
        "SSH_TTY",
        "TEAMCITY_VERSION",
        "TERM",
        "TF_BUILD",
        "TRAVIS",
        "WAYLAND_DISPLAY",
    ]
    .into_iter()
    .filter_map(|name| env::var(name).ok().map(|value| (name.to_string(), value)))
    .collect();
    let machine_output_requested = cli.quiet
        || cli.format.is_some_and(|format| {
            matches!(
                format,
                pkmgr::ui::output::OutputFormat::Json | pkmgr::ui::output::OutputFormat::Plain
            )
        })
        || cli
            .color
            .as_deref()
            .is_some_and(|color| matches!(color, "off" | "false" | "no" | "0"));
    if machine_output_requested && matches!(cli.ui, Some(pkmgr::core::ui_mode::UiMode::Tui)) {
        anyhow::bail!("machine-readable or plain output cannot be combined with `--ui tui`");
    }
    let selected_ui = if machine_output_requested && cli.ui.is_none() {
        Some(pkmgr::core::ui_mode::UiMode::Cli)
    } else {
        cli.ui
    };
    let ui_mode = pkmgr::core::ui_mode::detect_ui_mode(
        selected_ui,
        &config.defaults.ui_mode,
        &environment,
        pkmgr::core::ui_mode::RuntimeCapabilities {
            gui_supported: false,
            tui_supported: true,
            stdin_tty: std::io::stdin().is_terminal(),
            stdout_tty: std::io::stdout().is_terminal(),
            tui_requires_formatting: true,
            machine_output_requested,
            local_windows_session: false,
            local_macos_session: false,
        },
    )?;
    if ui_mode == pkmgr::core::ui_mode::DetectedUiMode::Gui {
        anyhow::bail!("GUI mode is not included in this project; use `--ui tui` or `--ui cli`");
    }
    let theme = pkmgr::ui::theme::Theme::from_setting(&config.defaults.theme)?;
    let output = Output::with_color_override_and_theme(
        &config.defaults.color_output,
        cli.color.as_deref(),
        config.defaults.emoji_enabled,
        cli.verbose || cli.debug,
        ui_mode,
        theme,
    );
    let output = match cli.format {
        Some(format) => output.with_format(format),
        None => output,
    };

    // Execute the command and flush structured output after all cloned writers finish.
    let output_flush = output.clone();
    let result = pkmgr::commands::execute(cli, config, output).await;
    output_flush.finish()?;
    result
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    use super::select_operation;

    struct DropFlag(Arc<AtomicBool>);

    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    #[tokio::test]
    async fn interrupt_aborts_the_operation_and_drops_its_resources() {
        let dropped = Arc::new(AtomicBool::new(false));
        let operation_dropped = Arc::clone(&dropped);
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let operation = tokio::spawn(async move {
            let _resource = DropFlag(operation_dropped);
            let _ = started_tx.send(());
            std::future::pending::<anyhow::Result<()>>().await
        });
        started_rx.await.expect("operation should start");

        let result = select_operation(operation, async { Ok(()) }).await;

        assert!(result.is_err());
        assert!(dropped.load(Ordering::Acquire));
    }
}
