use std::process::{Command, Output};

fn run(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pkmgr"))
        .args(arguments)
        .output()
        .expect("run pkmgr CLI")
}

fn complete(shell: &str, words: &[&str], index: usize) -> Vec<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_pkmgr"))
        .env("COMPLETE", shell)
        .env("_CLAP_COMPLETE_INDEX", index.to_string())
        .arg("--")
        .args(words)
        .output()
        .expect("run pkmgr shell completion");
    assert!(
        output.status.success(),
        "{shell}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty(), "{shell}");
    String::from_utf8(output.stdout)
        .expect("UTF-8 completion candidates")
        .lines()
        .map(|candidate| {
            candidate
                .split(['\t', ':'])
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[test]
fn built_in_shell_init_prints_only_the_eval_command_before_config_loading() {
    let output = run(&["--shell", "init", "bash"]);

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout)
            .expect("UTF-8 stdout")
            .trim(),
        "source <(pkmgr --shell completions bash)"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn built_in_completions_emit_runtime_registration_to_stdout() {
    let output = run(&["--shell", "completions", "fish"]);
    let script = String::from_utf8(output.stdout).expect("UTF-8 completion script");

    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert!(script.contains("COMPLETE"));
    assert!(script.contains("pkmgr"));
}

#[test]
fn each_supported_shell_completes_commands_flags_and_values_in_both_orders() {
    for shell in ["bash", "zsh", "fish", "powershell", "pwsh"] {
        let commands = complete(shell, &["pkmgr", "--quiet", "inst"], 2);
        assert!(
            commands.contains(&"install".to_string()),
            "{shell}: {commands:?}"
        );
        assert!(
            complete(shell, &["pkmgr", "install", "--for"], 2).contains(&"--force".to_string()),
            "{shell}: flag after command"
        );
        assert!(
            complete(shell, &["pkmgr", "install", "--ui", ""], 3).contains(&"tui".to_string()),
            "{shell}: flag value"
        );
        assert!(
            complete(shell, &["pkmgr", "--shell", "com"], 2).contains(&"completions".to_string()),
            "{shell}: shell action"
        );
        assert!(
            complete(shell, &["pkmgr", "--color", "a"], 2).contains(&"auto".to_string()),
            "{shell}: color value"
        );
    }
}

#[test]
fn unsupported_shell_completions_exit_with_usage_status_and_stderr_message() {
    let output = run(&["--shell", "completions", "sh"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let error = String::from_utf8(output.stderr).expect("UTF-8 stderr");
    let expected =
        pkmgr::common::i18n::text_with("shell.builtin.completions_unsupported", &[("shell", "sh")]);
    assert!(error.contains(&expected));
}
