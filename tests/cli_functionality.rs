use std::process::{Command, Output};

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
fn shell_status_and_script_generation_are_available() {
    assert_success(&["shell", "env"]);
    assert!(!assert_success(&["shell", "load", "bash"]).is_empty());
    assert!(!assert_success(&["shell", "add"]).is_empty());
}
