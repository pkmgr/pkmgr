use std::process::{Command, Output};
use std::thread;
use std::time::Duration;
use uuid::Uuid;

const DISTROS: [(&str, &str); 4] = [
    ("debian/12", "debian"),
    ("ubuntu/22.04", "ubuntu"),
    ("fedora/39", "fedora"),
    ("almalinux/9", "alma"),
];

struct IncusInstance {
    name: String,
    created: bool,
}

impl IncusInstance {
    fn launch(image: &str, distro: &str) -> Self {
        let name = format!("pkmgr-test-{distro}-{}", Uuid::new_v4().simple());
        let instance = Self {
            name,
            created: false,
        };
        let output = incus(&["launch", &format!("images:{image}"), &instance.name]);
        if !output.status.success() {
            panic!("could not launch {image}: {}", output_text(&output));
        }

        let mut instance = instance;
        instance.created = true;
        instance.wait_until_ready();
        instance
    }

    fn wait_until_ready(&self) {
        for _ in 0..60 {
            let output = incus(&["exec", &self.name, "--", "true"]);
            if output.status.success() {
                return;
            }
            thread::sleep(Duration::from_secs(2));
        }
        panic!("Incus instance {} did not become ready", self.name);
    }

    fn install_test_binary(&self) {
        let binary = std::env::var("PKMGR_INCUS_BINARY")
            .expect("test-incus must provide the static release binary path");
        let destination = format!("{}/tmp/pkmgr", self.name);
        let output = incus(&["file", "push", &binary, &destination]);
        assert_success(&output, "copy test binary");

        let output = incus(&["exec", &self.name, "--", "chmod", "+x", "/tmp/pkmgr"]);
        assert_success(&output, "make test binary executable");
    }

    fn run_binary(&self, arguments: &[&str]) -> Output {
        let mut command = vec!["exec", &self.name, "--", "/tmp/pkmgr"];
        command.extend_from_slice(arguments);
        incus(&command)
    }
}

impl Drop for IncusInstance {
    fn drop(&mut self) {
        if self.created {
            let output = incus(&["delete", "--force", &self.name]);
            assert_success(&output, "remove test Incus instance");
        }
    }
}

fn incus(arguments: &[&str]) -> Output {
    Command::new("timeout")
        .args(["-k", "30", "300", "incus"])
        .args(arguments)
        .output()
        .expect("run bounded Incus command")
}

fn assert_success(output: &Output, action: &str) {
    assert!(
        output.status.success(),
        "{action} failed with {}: {}",
        output.status,
        output_text(output)
    );
}

fn output_text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn incus_test_mode_enabled(value: Option<&str>) -> bool {
    let Some(value) = value else {
        return false;
    };
    if value.trim().is_empty() {
        return false;
    }
    match pkmgr::core::boolean::parse(value) {
        Some(enabled) => enabled,
        None => {
            log::warn!("Ignoring unrecognized boolean value for PKMGR_INCUS_TESTS");
            false
        }
    }
}

#[test]
fn static_binary_smokes_across_linux_distributions_when_requested() {
    if !incus_test_mode_enabled(std::env::var("PKMGR_INCUS_TESTS").ok().as_deref()) {
        return;
    }

    for (image, distro) in DISTROS {
        let instance = IncusInstance::launch(image, distro);
        instance.install_test_binary();

        assert_success(&instance.run_binary(&["--version"]), "version smoke test");
        assert_success(&instance.run_binary(&["--help"]), "help smoke test");

        let search_output = instance.run_binary(&["search", "vim"]);
        let search_text = output_text(&search_output).to_lowercase();
        assert!(
            search_text.contains("vim") || search_text.contains("searching"),
            "search smoke test produced no expected output: {search_text}"
        );

        assert_success(
            &instance.run_binary(&["list", "installed"]),
            "installed package list smoke test",
        );
        drop(instance);
    }
}

#[test]
fn incus_test_mode_boolean_gate_defaults_and_validates() {
    assert!(!incus_test_mode_enabled(None));
    assert!(!incus_test_mode_enabled(Some("  ")));
    assert!(incus_test_mode_enabled(Some("  YES ")));
    assert!(!incus_test_mode_enabled(Some("disabled")));
    assert!(!incus_test_mode_enabled(Some("maybe")));
}
