use std::process::{Command, Output};

mod common;

use common::project_tempdir;

fn run(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pkmgr"))
        .args(arguments)
        .output()
        .expect("run pkmgr CLI")
}

fn assert_success(arguments: &[&str]) -> String {
    let output = run(arguments);
    assert!(
        output.status.success(),
        "pkmgr {arguments:?} failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8 CLI output")
}

#[test]
fn version_and_help_are_available() {
    assert!(assert_success(&["--version"]).contains("pkmgr "));
    assert!(assert_success(&["--help"]).contains("Usage: pkmgr"));
}

#[test]
fn help_documents_the_supported_exit_codes() {
    let help = assert_success(&["--help"]);

    for code in ["65", "66", "69", "74", "75", "77", "78"] {
        assert!(help.contains(code), "help must document exit code {code}");
    }
}

#[test]
fn invalid_configuration_returns_78_and_reports_the_error_on_stderr() {
    let temp = project_tempdir();
    let config_root = temp.path().join("config");
    let config_dir = config_root
        .join(pkmgr::core::build_info::INTERNAL_ORG)
        .join(pkmgr::core::build_info::INTERNAL_NAME);
    std::fs::create_dir_all(&config_dir).expect("create isolated config directory");
    std::fs::write(config_dir.join("config.toml"), "defaults = [\n").expect("write invalid config");

    let output = Command::new(env!("CARGO_BIN_EXE_pkmgr"))
        .args(["--ui", "cli", "about"])
        .env("HOME", temp.path())
        .env("XDG_CONFIG_HOME", config_root)
        .env("XDG_DATA_HOME", temp.path().join("data"))
        .env("XDG_CACHE_HOME", temp.path().join("cache"))
        .output()
        .expect("run pkmgr with invalid config");

    assert_eq!(output.status.code(), Some(78));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 stderr");
    assert!(stderr.starts_with("error: "), "unexpected stderr: {stderr}");
    assert!(
        stderr.contains("parse config file"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn shell_status_and_script_generation_are_available() {
    assert_success(&["shell", "env"]);
    assert!(!assert_success(&["shell", "load", "bash"]).is_empty());
    assert!(!assert_success(&["shell", "add"]).is_empty());
}
