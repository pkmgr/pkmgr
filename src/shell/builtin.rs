use crate::commands::Cli;
use crate::shell::{ShellType, completion::CompletionGenerator};
use clap::{CommandFactory, error::ErrorKind};

#[derive(Debug, Clone, PartialEq)]
enum BuiltinShell {
    Bash,
    Zsh,
    Fish,
    PowerShell,
    Posix(String),
}

impl BuiltinShell {
    fn parse(value: &str) -> Option<Self> {
        let shell_name = value
            .rsplit(['/', '\\'])
            .next()?
            .strip_suffix(".exe")
            .unwrap_or_else(|| value.rsplit(['/', '\\']).next().unwrap_or(value))
            .to_ascii_lowercase();

        match shell_name.as_str() {
            "bash" => Some(Self::Bash),
            "zsh" => Some(Self::Zsh),
            "fish" => Some(Self::Fish),
            "pwsh" | "powershell" => Some(Self::PowerShell),
            "sh" | "dash" | "ksh" => Some(Self::Posix(shell_name)),
            _ => None,
        }
    }

    fn shell_type(&self) -> Option<ShellType> {
        match self {
            Self::Bash => Some(ShellType::Bash),
            Self::Zsh => Some(ShellType::Zsh),
            Self::Fish => Some(ShellType::Fish),
            Self::PowerShell => Some(ShellType::PowerShell),
            Self::Posix(_) => None,
        }
    }
}

pub fn execute(arguments: &[String], detected_shell: Option<&str>) -> Result<String, clap::Error> {
    if !(1..=2).contains(&arguments.len()) {
        return Err(usage_error(crate::common::i18n::text(
            "shell.builtin.invalid_arity",
        )));
    }

    let action = arguments[0].as_str();
    if !matches!(action, "completions" | "init") {
        return Err(usage_error(crate::common::i18n::text(
            "shell.builtin.invalid_action",
        )));
    }

    let shell_name = arguments
        .get(1)
        .map(String::as_str)
        .or(detected_shell)
        .ok_or_else(|| {
            usage_error(crate::common::i18n::text(
                "shell.builtin.shell_not_detected",
            ))
        })?;
    let shell = BuiltinShell::parse(shell_name).ok_or_else(|| {
        usage_error(crate::common::i18n::text_with(
            "shell.builtin.unsupported_shell",
            &[("shell", shell_name)],
        ))
    })?;

    match action {
        "completions" => {
            let shell_type = shell.shell_type().ok_or_else(|| {
                usage_error(crate::common::i18n::text_with(
                    "shell.builtin.completions_unsupported",
                    &[("shell", shell_name)],
                ))
            })?;
            CompletionGenerator::new(shell_type)
                .generate()
                .map_err(|error| usage_error(error.to_string()))
        }
        "init" => Ok(init_command(&shell).to_string()),
        _ => Err(usage_error(crate::common::i18n::text(
            "shell.builtin.invalid_action",
        ))),
    }
}

fn init_command(shell: &BuiltinShell) -> String {
    match shell {
        BuiltinShell::Bash => "source <(pkmgr --shell completions bash)".to_owned(),
        BuiltinShell::Zsh => "source <(pkmgr --shell completions zsh)".to_owned(),
        BuiltinShell::Fish => "pkmgr --shell completions fish | source".to_owned(),
        BuiltinShell::PowerShell => {
            "Invoke-Expression (& pkmgr --shell completions powershell)".to_owned()
        }
        BuiltinShell::Posix(_) => format!(
            "# {}",
            crate::common::i18n::text("shell.builtin.posix_unsupported")
        ),
    }
}

fn usage_error(message: impl Into<String>) -> clap::Error {
    let mut command = Cli::command();
    crate::commands::localize_help(&mut command, "cli");
    command.error(ErrorKind::InvalidValue, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_prints_eval_ready_commands_for_supported_shells() {
        for (shell, expected) in [
            ("/bin/bash", "source <(pkmgr --shell completions bash)"),
            ("/bin/zsh", "source <(pkmgr --shell completions zsh)"),
            ("/usr/bin/fish", "pkmgr --shell completions fish | source"),
            (
                "pwsh.exe",
                "Invoke-Expression (& pkmgr --shell completions powershell)",
            ),
        ] {
            assert_eq!(
                execute(&["init".to_string()], Some(shell)).expect("init command"),
                expected
            );
        }
    }

    #[test]
    fn posix_shell_init_is_a_safe_noop_and_completions_are_usage_errors() {
        let init = execute(&["init".to_string(), "dash".to_string()], None)
            .expect("POSIX shell init is a no-op");
        assert!(init.starts_with('#'));

        let error = execute(&["completions".to_string(), "sh".to_string()], None)
            .expect_err("POSIX shells have no completion scripts");
        assert_eq!(error.kind(), ErrorKind::InvalidValue);
    }

    #[test]
    fn completions_register_runtime_lookup_for_supported_shells() {
        for shell in ["bash", "zsh", "fish", "powershell", "pwsh"] {
            let script = execute(&["completions".to_string(), shell.to_string()], None)
                .expect("generate completion script");
            assert!(script.contains("COMPLETE"), "{shell}");
            assert!(script.contains("pkmgr"), "{shell}");
        }
    }

    #[test]
    fn invalid_actions_arity_and_undetected_shells_are_usage_errors() {
        for (arguments, detected) in [
            (vec![], Some("bash")),
            (
                vec!["init".to_string(), "bash".to_string(), "extra".to_string()],
                None,
            ),
            (vec!["unknown".to_string()], Some("bash")),
            (vec!["init".to_string()], None),
        ] {
            let error = execute(&arguments, detected).expect_err("invalid shell request");
            assert_eq!(error.kind(), ErrorKind::InvalidValue);
        }
    }
}
