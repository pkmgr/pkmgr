use crate::commands::Cli;
use crate::shell::ShellType;
use anyhow::Result;
use clap::CommandFactory;
use clap_complete::env::{Bash, CompleteEnv, EnvCompleter, Fish, Powershell, Shells, Zsh};
use std::collections::HashSet;
use std::ffi::OsString;

pub struct CompletionGenerator {
    shell: ShellType,
}

impl CompletionGenerator {
    pub fn new(shell: ShellType) -> Self {
        Self { shell }
    }

    pub fn generate(&self) -> Result<String> {
        let mut output = Vec::new();
        match self.shell {
            ShellType::Bash => FilteredCompleter(Bash).write_registration(
                "COMPLETE",
                "pkmgr",
                "pkmgr",
                "pkmgr",
                &mut output,
            )?,
            ShellType::Zsh => FilteredCompleter(Zsh).write_registration(
                "COMPLETE",
                "pkmgr",
                "pkmgr",
                "pkmgr",
                &mut output,
            )?,
            ShellType::Fish => FilteredCompleter(Fish).write_registration(
                "COMPLETE",
                "pkmgr",
                "pkmgr",
                "pkmgr",
                &mut output,
            )?,
            ShellType::PowerShell => FilteredCompleter(Powershell).write_registration(
                "COMPLETE",
                "pkmgr",
                "pkmgr",
                "pkmgr",
                &mut output,
            )?,
            _ => anyhow::bail!(
                "{}",
                crate::common::i18n::text_with(
                    "shell.errors.unsupported_completion_shell",
                    &[("shell", &format!("{:?}", self.shell))]
                )
            ),
        }
        Ok(String::from_utf8(output)?)
    }
}

pub fn complete_from_environment(binary_name: String) {
    let bash = FilteredCompleter(Bash);
    let zsh = FilteredCompleter(Zsh);
    let fish = FilteredCompleter(Fish);
    let powershell = FilteredCompleter(Powershell);
    let shells: [&dyn EnvCompleter; 4] = [&bash, &zsh, &fish, &powershell];
    CompleteEnv::with_factory(completion_command)
        .bin(binary_name)
        .shells(Shells(&shells))
        .complete();
}

struct FilteredCompleter<S>(S);

impl<S: EnvCompleter> EnvCompleter for FilteredCompleter<S> {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn is(&self, name: &str) -> bool {
        self.0.is(name)
    }

    fn write_registration(
        &self,
        var: &str,
        name: &str,
        bin: &str,
        completer: &str,
        buf: &mut dyn std::io::Write,
    ) -> Result<(), std::io::Error> {
        self.0.write_registration(var, name, bin, completer, buf)
    }

    fn write_complete(
        &self,
        cmd: &mut clap::Command,
        args: Vec<OsString>,
        current_dir: Option<&std::path::Path>,
        buf: &mut dyn std::io::Write,
    ) -> Result<(), std::io::Error> {
        let separator = std::env::var("_CLAP_IFS").unwrap_or_else(|_| "\n".to_string());
        let index = std::env::var("_CLAP_COMPLETE_INDEX")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(args.len());
        self.write_complete_at(cmd, args, current_dir, index, &separator, buf)
    }
}

impl<S: EnvCompleter> FilteredCompleter<S> {
    fn write_complete_at(
        &self,
        cmd: &mut clap::Command,
        args: Vec<OsString>,
        current_dir: Option<&std::path::Path>,
        index: usize,
        separator: &str,
        buf: &mut dyn std::io::Write,
    ) -> Result<(), std::io::Error> {
        let mut raw = Vec::new();
        self.0
            .write_complete(cmd, args.clone(), current_dir, &mut raw)?;
        let candidates = String::from_utf8_lossy(&raw);
        let filtered = filter_repeated_flags(cmd, &args, index, candidates.split(separator));
        for (position, candidate) in filtered.iter().enumerate() {
            if position > 0 {
                buf.write_all(separator.as_bytes())?;
            }
            buf.write_all(candidate.as_bytes())?;
        }
        Ok(())
    }
}

fn filter_repeated_flags<'a>(
    cmd: &mut clap::Command,
    args: &[OsString],
    index: usize,
    candidates: impl Iterator<Item = &'a str>,
) -> Vec<String> {
    let mut active = &*cmd;
    for token in args.iter().take(index).filter_map(|value| value.to_str()) {
        if !token.starts_with('-')
            && let Some(subcommand) = active.find_subcommand(token)
        {
            active = subcommand;
        }
    }

    let root = &*cmd;
    let used: HashSet<String> = args
        .iter()
        .take(index)
        .filter_map(|value| value.to_str())
        .filter_map(|token| option_id(active, token).or_else(|| option_id(root, token)))
        .collect();

    candidates
        .filter(|candidate| {
            option_id(active, candidate)
                .or_else(|| option_id(root, candidate))
                .is_none_or(|id| !used.contains(&id))
        })
        .map(str::to_string)
        .collect()
}

fn option_id(command: &clap::Command, token: &str) -> Option<String> {
    let name = token
        .strip_prefix("--")
        .or_else(|| token.strip_prefix('-'))
        .unwrap_or(token);
    let name = name.split('=').next().unwrap_or(name);
    command
        .get_arguments()
        .find(|arg| {
            arg.get_long().is_some_and(|long| long == name)
                || (name.len() == 1
                    && name.chars().next().is_some_and(|short| {
                        arg.get_short().is_some_and(|candidate| candidate == short)
                    }))
        })
        .map(|arg| arg.get_id().as_str().to_string())
}

pub fn shell_argument_completer() -> clap_complete::engine::ArgValueCompleter {
    clap_complete::engine::ArgValueCompleter::new(ShellArgumentCompleter)
}

struct ShellArgumentCompleter;

impl clap_complete::engine::ValueCompleter for ShellArgumentCompleter {
    fn complete(&self, current: &std::ffi::OsStr) -> Vec<clap_complete::CompletionCandidate> {
        self.complete_at(0, current)
    }

    fn complete_at(
        &self,
        arg_index: usize,
        current: &std::ffi::OsStr,
    ) -> Vec<clap_complete::CompletionCandidate> {
        let Some(current) = current.to_str() else {
            return Vec::new();
        };
        let values = match arg_index {
            0 => &["completions", "init"][..],
            1 => &[
                "bash",
                "zsh",
                "fish",
                "powershell",
                "pwsh",
                "sh",
                "dash",
                "ksh",
            ][..],
            _ => &[][..],
        };
        values
            .iter()
            .filter(|value| value.starts_with(current))
            .map(|value| clap_complete::CompletionCandidate::new(*value))
            .collect()
    }
}

pub fn completion_command() -> clap::Command {
    let mut command = Cli::command()
        .mut_arg("profile", |arg| {
            arg.add(clap_complete::engine::ArgValueCompleter::new(
                profile_completions,
            ))
        })
        .mut_arg("color", |arg| {
            arg.add(clap_complete::engine::ArgValueCompleter::new(
                color_completions,
            ))
        });
    crate::commands::localize_help(&mut command, "cli");
    command
}

fn color_completions(current: &std::ffi::OsStr) -> Vec<clap_complete::CompletionCandidate> {
    let Some(current) = current.to_str() else {
        return Vec::new();
    };
    std::iter::once("auto")
        .chain(crate::core::boolean::TRUTHY_WORDS.iter().copied())
        .chain(crate::core::boolean::FALSEY_WORDS.iter().copied())
        .filter(|value| value.starts_with(&current.to_ascii_lowercase()))
        .map(clap_complete::CompletionCandidate::new)
        .collect()
}

fn profile_completions(current: &std::ffi::OsStr) -> Vec<clap_complete::CompletionCandidate> {
    let Some(current) = current.to_str() else {
        return Vec::new();
    };
    profile_candidates(
        crate::profile::Profile::list_all().unwrap_or_default(),
        current,
    )
}

fn profile_candidates(
    profiles: impl IntoIterator<Item = String>,
    current: &str,
) -> Vec<clap_complete::CompletionCandidate> {
    profiles
        .into_iter()
        .filter(|profile| profile.starts_with(current))
        .map(clap_complete::CompletionCandidate::new)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn complete(words: &[&str], index: usize) -> Vec<String> {
        let mut command = completion_command();
        let args: Vec<OsString> = words.iter().map(OsString::from).collect();
        let completions = clap_complete::engine::complete(&mut command, args.clone(), index, None)
            .expect("completion request")
            .into_iter()
            .map(|candidate| candidate.get_value().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        filter_repeated_flags(
            &mut command,
            &args,
            index,
            completions.iter().map(String::as_str),
        )
    }

    #[test]
    fn completion_registration_uses_the_binary_for_every_supported_shell() {
        for shell in [
            ShellType::Bash,
            ShellType::Zsh,
            ShellType::Fish,
            ShellType::PowerShell,
        ] {
            let script = CompletionGenerator::new(shell.clone())
                .generate()
                .expect("generate runtime completion registration");
            assert!(script.contains("COMPLETE"), "{shell:?}");
            assert!(script.contains("pkmgr"), "{shell:?}");
        }
        assert!(
            CompletionGenerator::new(ShellType::Nushell)
                .generate()
                .is_err()
        );
        assert!(
            CompletionGenerator::new(ShellType::Unknown)
                .generate()
                .is_err()
        );
    }

    #[test]
    fn completion_uses_the_shared_cli_definition_in_either_argument_order() {
        let command_after_global_flag = complete(&["pkmgr", "--quiet", "inst"], 2);
        assert!(command_after_global_flag.contains(&"install".to_string()));

        let flag_after_command = complete(&["pkmgr", "install", "--for"], 2);
        assert!(flag_after_command.contains(&"--force".to_string()));

        let command_after_ui_flag = complete(&["pkmgr", "--ui", "cli", "inst"], 3);
        assert!(command_after_ui_flag.contains(&"install".to_string()));
    }

    #[test]
    fn completion_offers_ui_values_and_does_not_repeat_used_flags() {
        let ui_values = complete(&["pkmgr", "install", "--ui", ""], 3);
        for value in ["gui", "tui", "cli"] {
            assert!(ui_values.contains(&value.to_string()), "{value}");
        }

        let repeated_flag = complete(&["pkmgr", "--quiet", "--qu"], 2);
        assert!(!repeated_flag.contains(&"--quiet".to_string()));
    }

    #[test]
    fn completion_offers_shell_actions_shell_names_and_color_values() {
        let shell_actions = complete(&["pkmgr", "--shell", "i"], 2);
        assert!(shell_actions.contains(&"init".to_string()));

        let shell_names = complete(&["pkmgr", "--shell", "completions", "p"], 3);
        assert!(shell_names.contains(&"powershell".to_string()));
        assert!(shell_names.contains(&"pwsh".to_string()));

        let color_values = complete(&["pkmgr", "--color", "a"], 2);
        assert!(color_values.contains(&"auto".to_string()));
        assert!(color_values.contains(&"allow".to_string()));
        assert!(complete(&["pkmgr", "--color", "n"], 2).contains(&"none".to_string()));
    }

    #[test]
    fn completion_does_not_repeat_flags_after_short_or_long_aliases() {
        let used_short = complete(&["pkmgr", "-q", "install", "--"], 3);
        assert!(!used_short.contains(&"--quiet".to_string()));
        assert!(used_short.contains(&"--force".to_string()));

        let used_long = complete(&["pkmgr", "--quiet", "install", "--"], 3);
        assert!(!used_long.contains(&"--quiet".to_string()));
    }

    #[test]
    fn shell_argument_completion_distinguishes_action_from_shell_name() {
        use clap_complete::engine::ValueCompleter;
        let completer = ShellArgumentCompleter;
        let actions = completer.complete_at(0, std::ffi::OsStr::new("i"));
        assert_eq!(actions[0].get_value(), "init");
        let shells = completer.complete_at(1, std::ffi::OsStr::new("p"));
        assert_eq!(shells[0].get_value(), "powershell");
        assert_eq!(shells[1].get_value(), "pwsh");
    }

    #[test]
    fn profile_completion_looks_up_values_from_local_state() {
        let candidates = profile_candidates(
            [
                "default".to_string(),
                "developer".to_string(),
                "production".to_string(),
            ],
            "dev",
        );
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].get_value(), "developer");
    }
}
