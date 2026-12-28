use crate::common::i18n::text_with;
use anyhow::{Result, bail};
use clap::ValueEnum;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum UiMode {
    Gui,
    Tui,
    Cli,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedUiMode {
    Gui,
    Tui,
    Cli,
}

impl From<UiMode> for DetectedUiMode {
    fn from(mode: UiMode) -> Self {
        match mode {
            UiMode::Gui => Self::Gui,
            UiMode::Tui => Self::Tui,
            UiMode::Cli => Self::Cli,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RuntimeCapabilities {
    pub gui_supported: bool,
    pub tui_supported: bool,
    pub stdin_tty: bool,
    pub stdout_tty: bool,
    pub tui_requires_formatting: bool,
    pub machine_output_requested: bool,
    pub local_windows_session: bool,
    pub local_macos_session: bool,
}

pub fn detect_ui_mode(
    cli_mode: Option<UiMode>,
    configured_mode: &str,
    environment: &HashMap<String, String>,
    capabilities: RuntimeCapabilities,
) -> Result<DetectedUiMode> {
    if let Some(mode) = cli_mode {
        return Ok(mode.into());
    }
    if let Some(mode) = parse_mode(configured_mode, "configuration")? {
        return Ok(mode.into());
    }
    if let Some(mode) = environment
        .get("PKMGR_UI_MODE")
        .map(|value| parse_mode(value, "PKMGR_UI_MODE"))
        .transpose()?
        .flatten()
    {
        return Ok(mode.into());
    }

    let remote_shell = [
        "SSH_CONNECTION",
        "SSH_CLIENT",
        "SSH_TTY",
        "MOSH_IP",
        "MOSH_KEY",
    ]
    .iter()
    .any(|key| environment.contains_key(*key));
    let display_available = environment.contains_key("WAYLAND_DISPLAY")
        || environment.contains_key("DISPLAY")
        || capabilities.local_windows_session
        || capabilities.local_macos_session;

    let automation_context = environment_truthy(environment, "CI")
        || [
            "GITHUB_ACTIONS",
            "GITLAB_CI",
            "CIRCLECI",
            "BUILDKITE",
            "TF_BUILD",
            "APPVEYOR",
            "TRAVIS",
        ]
        .iter()
        .any(|key| environment_truthy(environment, key))
        || ["JENKINS_URL", "TEAMCITY_VERSION"]
            .iter()
            .any(|key| environment.get(*key).is_some_and(|value| !value.is_empty()));

    if capabilities.gui_supported
        && !remote_shell
        && !automation_context
        && display_available
        && capabilities.stdin_tty
        && capabilities.stdout_tty
    {
        return Ok(DetectedUiMode::Gui);
    }

    let plain_or_noninteractive = !capabilities.stdin_tty
        || !capabilities.stdout_tty
        || environment
            .get("TERM")
            .is_some_and(|term| term.eq_ignore_ascii_case("dumb"))
        || automation_context
        || (capabilities.tui_requires_formatting
            && environment
                .get("NO_COLOR")
                .is_some_and(|value| !value.is_empty()))
        || capabilities.machine_output_requested;

    if capabilities.tui_supported && !plain_or_noninteractive {
        Ok(DetectedUiMode::Tui)
    } else {
        Ok(DetectedUiMode::Cli)
    }
}

fn parse_mode(value: &str, source: &str) -> Result<Option<UiMode>> {
    if value.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    match value.to_ascii_lowercase().as_str() {
        "gui" => Ok(Some(UiMode::Gui)),
        "tui" => Ok(Some(UiMode::Tui)),
        "cli" => Ok(Some(UiMode::Cli)),
        _ => bail!(text_with(
            "errors.ui.invalid_mode",
            &[("value", value), ("source", source)],
        )),
    }
}

fn environment_truthy(environment: &HashMap<String, String>, name: &str) -> bool {
    let Some(value) = environment.get(name) else {
        return false;
    };
    if value.trim().is_empty() {
        return false;
    }
    match crate::core::boolean::parse(value) {
        Some(enabled) => enabled,
        None => {
            log::warn!(
                target: crate::core::logging::event_ids::CONFIG_BOOLEAN_INVALID,
                "Ignoring unrecognized boolean value for {name}"
            );
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capabilities() -> RuntimeCapabilities {
        RuntimeCapabilities {
            gui_supported: false,
            tui_supported: true,
            stdin_tty: true,
            stdout_tty: true,
            tui_requires_formatting: true,
            machine_output_requested: false,
            local_windows_session: false,
            local_macos_session: false,
        }
    }

    #[test]
    fn explicit_cli_mode_precedes_configuration_and_environment() {
        let environment = HashMap::from([("PKMGR_UI_MODE".to_string(), "gui".to_string())]);
        assert_eq!(
            detect_ui_mode(Some(UiMode::Cli), "tui", &environment, capabilities())
                .expect("select CLI mode"),
            DetectedUiMode::Cli
        );
    }

    #[test]
    fn configured_mode_precedes_environment_and_auto_detection() {
        let environment = HashMap::from([("PKMGR_UI_MODE".to_string(), "cli".to_string())]);
        assert_eq!(
            detect_ui_mode(None, "tui", &environment, capabilities())
                .expect("select configured mode"),
            DetectedUiMode::Tui
        );
    }

    #[test]
    fn environment_mode_overrides_automatic_detection() {
        let environment = HashMap::from([("PKMGR_UI_MODE".to_string(), "cli".to_string())]);
        assert_eq!(
            detect_ui_mode(None, "auto", &environment, capabilities())
                .expect("select environment mode"),
            DetectedUiMode::Cli
        );
    }

    #[test]
    fn automatic_detection_uses_tui_only_for_formatted_interactive_terminals() {
        let environment = HashMap::new();
        assert_eq!(
            detect_ui_mode(None, "auto", &environment, capabilities()).expect("detect TUI"),
            DetectedUiMode::Tui
        );

        for (key, value) in [("TERM", "dumb"), ("CI", "true"), ("NO_COLOR", "1")] {
            let environment = HashMap::from([(key.to_string(), value.to_string())]);
            assert_eq!(
                detect_ui_mode(None, "auto", &environment, capabilities()).expect("detect CLI"),
                DetectedUiMode::Cli,
                "{key}={value}"
            );
        }

        let mut noninteractive = capabilities();
        noninteractive.stdout_tty = false;
        assert_eq!(
            detect_ui_mode(None, "auto", &environment, noninteractive).expect("detect CLI"),
            DetectedUiMode::Cli
        );
    }

    #[test]
    fn any_nonempty_no_color_value_blocks_color_dependent_tui() {
        let environment = HashMap::from([("NO_COLOR".to_string(), "0".to_string())]);
        assert_eq!(
            detect_ui_mode(None, "auto", &environment, capabilities()).expect("detect CLI"),
            DetectedUiMode::Cli
        );

        let environment = HashMap::from([("NO_COLOR".to_string(), "1".to_string())]);
        assert_eq!(
            detect_ui_mode(None, "auto", &environment, capabilities()).expect("detect CLI"),
            DetectedUiMode::Cli
        );
    }

    #[test]
    fn gui_requires_a_local_display_and_is_blocked_in_remote_shells() {
        let mut gui = capabilities();
        gui.gui_supported = true;
        let display = HashMap::from([("WAYLAND_DISPLAY".to_string(), "wayland-0".to_string())]);
        assert_eq!(
            detect_ui_mode(None, "auto", &display, gui).expect("select GUI"),
            DetectedUiMode::Gui
        );

        for key in [
            "SSH_CONNECTION",
            "SSH_CLIENT",
            "SSH_TTY",
            "MOSH_IP",
            "MOSH_KEY",
        ] {
            let environment = HashMap::from([
                ("WAYLAND_DISPLAY".to_string(), "wayland-0".to_string()),
                (key.to_string(), "remote".to_string()),
            ]);
            assert_eq!(
                detect_ui_mode(None, "auto", &environment, gui).expect("fallback to TUI"),
                DetectedUiMode::Tui,
                "{key} blocks GUI selection"
            );
        }
    }

    #[test]
    fn invalid_configured_or_environment_modes_are_reported() {
        assert!(detect_ui_mode(None, "unknown", &HashMap::new(), capabilities()).is_err());
        let environment = HashMap::from([("PKMGR_UI_MODE".to_string(), "unknown".to_string())]);
        assert!(detect_ui_mode(None, "auto", &environment, capabilities()).is_err());
    }

    #[test]
    fn known_ci_provider_contexts_select_cli() {
        for (key, value) in [
            ("CI", "true"),
            ("GITHUB_ACTIONS", "true"),
            ("GITLAB_CI", "true"),
            ("JENKINS_URL", "https://jenkins.example"),
        ] {
            let environment = HashMap::from([(key.to_string(), value.to_string())]);
            assert_eq!(
                detect_ui_mode(None, "auto", &environment, capabilities())
                    .expect("automation selects CLI"),
                DetectedUiMode::Cli,
                "{key} selects the plain CLI mode"
            );
        }
    }

    #[test]
    fn unknown_or_falsey_ci_value_does_not_force_cli_mode() {
        for value in ["", "false", "maybe"] {
            let environment = HashMap::from([("CI".to_string(), value.to_string())]);
            assert_eq!(
                detect_ui_mode(None, "auto", &environment, capabilities())
                    .expect("non-truthy CI value keeps interactive mode"),
                DetectedUiMode::Tui,
                "CI={value} is not truthy"
            );
        }
    }
}
