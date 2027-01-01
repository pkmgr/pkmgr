// Allow common clippy warnings that are intentional in this codebase
#![allow(clippy::too_many_arguments)]
#![allow(clippy::large_enum_variant)]
#![allow(clippy::module_inception)]

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fmt::{Display, Formatter};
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
async fn main() -> std::process::ExitCode {
    if rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .is_err()
    {
        eprintln!(
            "{}",
            pkmgr::common::i18n::text("app.errors.tls_provider_initialization")
        );
        return std::process::ExitCode::from(69);
    }

    // Initialize logging and error handling
    std::panic::set_hook(Box::new(|panic_info| {
        log::error!(
            target: pkmgr::core::logging::event_ids::APP_PANIC,
            "Fatal panic occurred"
        );
        if cfg!(debug_assertions) {
            let details = pkmgr::core::logging::sanitize(&panic_info.to_string());
            eprintln!(
                "{}",
                pkmgr::common::i18n::text_with(
                    "app.errors.internal_failure_details",
                    &[("details", &details)],
                )
            );
        } else {
            eprintln!(
                "{}",
                pkmgr::common::i18n::text("app.errors.internal_failure")
            );
        }
    }));

    let operation = tokio::spawn(run());
    match select_operation(operation, wait_for_shutdown_signal()).await {
        Ok(()) => {
            log::info!(
                target: pkmgr::core::logging::event_ids::APP_SHUTDOWN,
                "Application stopped"
            );
            std::process::ExitCode::from(0)
        }
        Err(error) => {
            log::error!(
                target: pkmgr::core::logging::event_ids::APP_OPERATION_FAILED,
                "Application operation failed"
            );
            log::info!(
                target: pkmgr::core::logging::event_ids::APP_SHUTDOWN,
                "Application stopped after an error"
            );
            let message = pkmgr::core::logging::sanitize(&error.to_string());
            eprintln!(
                "{}",
                pkmgr::common::i18n::text_with(
                    "app.errors.operation_failed",
                    &[("message", &message)],
                )
            );
            std::process::ExitCode::from(application_exit_code(&error))
        }
    }
}

fn application_exit_code(error: &anyhow::Error) -> u8 {
    if error.downcast_ref::<CliParseError>().is_some() {
        return 2;
    }
    if error.downcast_ref::<toml::de::Error>().is_some()
        || error.downcast_ref::<toml_edit::TomlError>().is_some()
    {
        return 78;
    }
    if error.downcast_ref::<serde_json::Error>().is_some() {
        return 65;
    }
    if error.downcast_ref::<which::Error>().is_some() {
        return 69;
    }
    if let Some(error) = error.downcast_ref::<reqwest::Error>() {
        return request_exit_code(error);
    }

    if let Some(error) = error.downcast_ref::<std::io::Error>() {
        return match error.kind() {
            std::io::ErrorKind::NotFound => 66,
            std::io::ErrorKind::PermissionDenied => 77,
            std::io::ErrorKind::InvalidInput | std::io::ErrorKind::InvalidData => 65,
            std::io::ErrorKind::Interrupted
            | std::io::ErrorKind::WouldBlock
            | std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::NotConnected => 75,
            _ => 74,
        };
    }

    1
}

#[derive(Debug)]
struct CliParseError(String);

impl Display for CliParseError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for CliParseError {}

fn request_exit_code(error: &reqwest::Error) -> u8 {
    if error.is_timeout() || error.is_connect() || error.is_body() {
        return 75;
    }

    if let Some(status) = error.status() {
        return match status {
            reqwest::StatusCode::NOT_FOUND => 66,
            reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN => 77,
            reqwest::StatusCode::REQUEST_TIMEOUT | reqwest::StatusCode::TOO_MANY_REQUESTS => 75,
            status if status.is_server_error() => 75,
            _ => 65,
        };
    }

    if error.is_builder() || error.is_redirect() || error.is_decode() {
        return 65;
    }
    if error.is_request() {
        return 75;
    }

    1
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
            signal.and_then(|()| {
                Err(anyhow::anyhow!(
                    "{}",
                    pkmgr::common::i18n::text("app.errors.operation_interrupted")
                ))
            })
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
    let args: Vec<OsString> = env::args_os().collect();
    let _instance_lock = if !startup_reset_is_skipped(&args) {
        let instance_lock = pkmgr::core::app_reset::run_startup_reset()?;
        let data_dir = pkmgr::core::config::Config::default().get_data_dir()?;
        pkmgr::core::migrations::run(&data_dir, None)?;
        Some(instance_lock)
    } else {
        None
    };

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
        pkmgr::core::logging::init(&config.logging)?;
        log::info!(
            target: pkmgr::core::logging::event_ids::APP_STARTED,
            "Application started"
        );
        let theme = pkmgr::ui::theme::Theme::from_setting(&config.defaults.theme)?;
        let output = Output::with_color_override_and_theme(
            &config.terminal.color,
            None,
            config.terminal.emoji,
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
    let mut command = Cli::command()
        .bin_name(program_name.clone())
        .version(pkmgr::core::build_info::VERSION);
    pkmgr::commands::localize_help(&mut command, "cli");
    let usage = command.render_usage().to_string();
    let matches = match command.try_get_matches_from(args) {
        Ok(matches) => matches,
        Err(error) => match error.kind() {
            clap::error::ErrorKind::DisplayHelp
            | clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            | clap::error::ErrorKind::DisplayVersion => {
                error.print()?;
                return Ok(());
            }
            _ => {
                return Err(anyhow::Error::new(CliParseError(
                    pkmgr::commands::localize_parse_error(&error, &usage),
                )));
            }
        },
    };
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
            "{}",
            pkmgr::common::i18n::text_with(
                "app.version.build_info",
                &[
                    ("program", &program_name),
                    ("version", pkmgr::core::build_info::VERSION),
                    ("commit", pkmgr::core::build_info::COMMIT_ID),
                    ("date", &pkmgr::core::build_info::display_build_date(),),
                ],
            )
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
        pkmgr::commands::localize_help(&mut command, "cli");
        command.print_help()?;
        println!();
        return Ok(());
    }

    // Configuration is loaded only after clap has handled help and version.
    let config = Config::load().await?;
    pkmgr::core::logging::init(&config.logging)?;
    log::info!(
        target: pkmgr::core::logging::event_ids::APP_STARTED,
        "Application started"
    );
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
            .is_some_and(pkmgr::core::boolean::is_falsey);
    if machine_output_requested && matches!(cli.ui, Some(pkmgr::core::ui_mode::UiMode::Tui)) {
        anyhow::bail!(
            "{}",
            pkmgr::common::i18n::text("cli.errors.machine_output_with_tui")
        );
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
        anyhow::bail!(
            "{}",
            pkmgr::common::i18n::text("cli.errors.gui_not_included")
        );
    }
    let theme = pkmgr::ui::theme::Theme::from_setting(&config.defaults.theme)?;
    let output = Output::with_color_override_and_theme(
        &config.terminal.color,
        cli.color.as_deref(),
        config.terminal.emoji,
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

fn startup_reset_is_skipped(args: &[OsString]) -> bool {
    if env::var_os("COMPLETE").is_some() {
        return true;
    }
    args.iter()
        .skip(1)
        .any(|arg| matches!(arg.to_str(), Some("--help" | "-h" | "--version" | "-v")))
        || args.windows(2).any(|pair| {
            matches!(pair[0].to_str(), Some("shell" | "--shell"))
                && pair[1].to_str() == Some("completions")
        })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    use super::{application_exit_code, select_operation, startup_reset_is_skipped};
    use pkmgr::utils::http_client;

    fn install_tls_provider() {
        static INSTALL: std::sync::Once = std::sync::Once::new();
        INSTALL.call_once(|| {
            rustls::crypto::aws_lc_rs::default_provider()
                .install_default()
                .expect("install AWS-LC TLS provider for binary tests");
        });
    }

    #[test]
    fn help_version_and_shell_completion_skip_startup_reset() {
        for args in [
            vec!["pkmgr", "--help"],
            vec!["pkmgr", "config", "--help"],
            vec!["pkmgr", "--version"],
            vec!["pkmgr", "shell", "completions", "bash"],
            vec!["pkmgr", "--shell", "completions", "fish"],
        ] {
            let args = args.into_iter().map(OsString::from).collect::<Vec<_>>();
            assert!(startup_reset_is_skipped(&args), "{args:?}");
        }

        let args = ["pkmgr", "list"]
            .into_iter()
            .map(OsString::from)
            .collect::<Vec<_>>();
        assert!(!startup_reset_is_skipped(&args));
    }

    #[test]
    fn runtime_errors_map_to_the_documented_exit_codes() {
        let cases = [
            (
                anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::NotFound)),
                66,
            ),
            (
                anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
                77,
            ),
            (
                anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::InvalidData)),
                65,
            ),
            (
                anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::Other)),
                74,
            ),
            (anyhow::Error::new(which::Error::CannotFindBinaryPath), 69),
        ];

        for (error, expected) in cases {
            assert_eq!(application_exit_code(&error), expected);
        }
    }

    #[test]
    fn invalid_configuration_maps_to_exit_code_78() {
        let error = toml::from_str::<toml::Value>("key = [").expect_err("invalid TOML");

        assert_eq!(application_exit_code(&anyhow::Error::new(error)), 78);
    }

    #[test]
    fn malformed_http_request_maps_to_exit_code_65() {
        install_tls_provider();
        let error = http_client::builder()
            .expect("build embedded-root HTTP client")
            .build()
            .expect("build HTTP client")
            .get("not a valid URL")
            .build()
            .expect_err("malformed URL must fail request construction");

        assert_eq!(application_exit_code(&anyhow::Error::new(error)), 65);
    }

    #[tokio::test]
    async fn temporary_http_failure_maps_to_exit_code_75() {
        install_tls_provider();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local HTTP test server");
        let address = listener.local_addr().expect("read local HTTP address");
        let client = http_client::builder()
            .expect("build embedded-root HTTP client")
            .timeout(std::time::Duration::from_millis(50))
            .build()
            .expect("build HTTP test client");
        let error = client
            .get(format!("http://{address}"))
            .send()
            .await
            .expect_err("silent local server must time out");

        assert_eq!(application_exit_code(&anyhow::Error::new(error)), 75);
    }

    #[tokio::test]
    async fn not_found_http_response_maps_to_exit_code_66() {
        install_tls_provider();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local HTTP test server");
        let address = listener.local_addr().expect("read local HTTP address");
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept HTTP request");
            let mut request = [0_u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut request).await;
            tokio::io::AsyncWriteExt::write_all(
                &mut stream,
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await
            .expect("send 404 response");
        });
        let response = http_client::builder()
            .expect("build embedded-root HTTP client")
            .build()
            .expect("build HTTP client")
            .get(format!("http://{address}"))
            .send()
            .await
            .expect("receive 404 response");
        let error = response
            .error_for_status()
            .expect_err("HTTP 404 must be returned as an error");
        server.await.expect("finish HTTP test server");

        assert_eq!(application_exit_code(&anyhow::Error::new(error)), 66);
    }

    #[tokio::test]
    async fn http_authentication_failure_maps_to_exit_code_77() {
        install_tls_provider();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local HTTP test server");
        let address = listener.local_addr().expect("read local HTTP address");
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept HTTP request");
            let mut request = [0_u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut request).await;
            tokio::io::AsyncWriteExt::write_all(
                &mut stream,
                b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await
            .expect("send 401 response");
        });
        let response = http_client::builder()
            .expect("build embedded-root HTTP client")
            .build()
            .expect("build HTTP client")
            .get(format!("http://{address}"))
            .send()
            .await
            .expect("receive 401 response");
        let error = response
            .error_for_status()
            .expect_err("HTTP 401 must be returned as an error");
        server.await.expect("finish HTTP test server");

        assert_eq!(application_exit_code(&anyhow::Error::new(error)), 77);
    }

    #[tokio::test]
    async fn server_error_http_response_maps_to_exit_code_75() {
        install_tls_provider();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local HTTP test server");
        let address = listener.local_addr().expect("read local HTTP address");
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept HTTP request");
            let mut request = [0_u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut request).await;
            tokio::io::AsyncWriteExt::write_all(
                &mut stream,
                b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await
            .expect("send 503 response");
        });
        let response = http_client::builder()
            .expect("build embedded-root HTTP client")
            .build()
            .expect("build HTTP client")
            .get(format!("http://{address}"))
            .send()
            .await
            .expect("receive 503 response");
        let error = response
            .error_for_status()
            .expect_err("HTTP 503 must be returned as an error");
        server.await.expect("finish HTTP test server");

        assert_eq!(application_exit_code(&anyhow::Error::new(error)), 75);
    }

    struct DropFlag {
        dropped: Arc<AtomicBool>,
        shutdown_requested: Arc<AtomicBool>,
    }

    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::Release);
            self.shutdown_requested
                .store(pkmgr::core::shutdown::is_requested(), Ordering::Release);
        }
    }

    #[tokio::test]
    async fn interrupt_aborts_the_operation_and_drops_its_resources() {
        let dropped = Arc::new(AtomicBool::new(false));
        let shutdown_requested = Arc::new(AtomicBool::new(false));
        let operation_dropped = Arc::clone(&dropped);
        let operation_shutdown_requested = Arc::clone(&shutdown_requested);
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let operation = tokio::spawn(async move {
            let _resource = DropFlag {
                dropped: operation_dropped,
                shutdown_requested: operation_shutdown_requested,
            };
            let _ = started_tx.send(());
            std::future::pending::<anyhow::Result<()>>().await
        });
        started_rx.await.expect("operation should start");

        let result = select_operation(operation, async { Ok(()) }).await;

        assert!(result.is_err());
        assert!(dropped.load(Ordering::Acquire));
        assert!(shutdown_requested.load(Ordering::Acquire));
    }
}
