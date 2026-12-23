use serde_json::Value;

#[test]
fn macos_release_docker_run_uses_project_container_convention() {
    let workflow = include_str!("../.github/workflows/release.yml");
    let invocation = workflow
        .split("docker run")
        .nth(1)
        .expect("macOS release workflow must run its Docker build");
    let invocation = invocation
        .split("\n          for artifact")
        .next()
        .expect("Docker invocation ends before artifact verification");

    assert!(
        invocation.starts_with(" --rm --no-healthcheck"),
        "one-shot Docker runs must disable the image healthcheck"
    );
    assert!(
        invocation.contains("--name \"$PROJECT_NAME-$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \\n' | cut -c1-8)\""),
        "Docker container names must use the project name and an 8-character random suffix"
    );
}

#[test]
fn runtime_images_upgrade_vulnerable_busybox_packages() {
    for file in ["Dockerfile", "Dockerfile.dev"] {
        let dockerfile = match file {
            "Dockerfile" => include_str!("../docker/Dockerfile"),
            "Dockerfile.dev" => include_str!("../docker/Dockerfile.dev"),
            _ => unreachable!(),
        };
        let runtime = dockerfile
            .split_once("FROM alpine:latest")
            .map(|(_, runtime)| runtime)
            .unwrap_or_else(|| panic!("{file} must have an Alpine runtime stage"));

        assert!(
            runtime.contains("apk upgrade --no-cache busybox busybox-binsh ssl_client"),
            "{file} must upgrade the patched BusyBox packages in its runtime stage"
        );
    }
}

#[test]
fn runtime_images_build_binaries_for_the_requested_architecture() {
    for (file, dockerfile) in [
        ("Dockerfile", include_str!("../docker/Dockerfile")),
        ("Dockerfile.dev", include_str!("../docker/Dockerfile.dev")),
    ] {
        assert!(
            dockerfile.contains("FROM --platform=$BUILDPLATFORM casjaysdev/rust:latest AS builder"),
            "{file} must run host build tools on BuildKit's native architecture"
        );
        assert!(
            dockerfile.contains("ARG TARGETARCH"),
            "{file} must read BuildKit's target architecture"
        );
        assert!(dockerfile.contains("amd64) TARGET=x86_64-unknown-linux-musl"));
        assert!(dockerfile.contains("arm64) TARGET=aarch64-unknown-linux-musl"));
        assert!(dockerfile.contains("--target \"$TARGET\""));
        assert!(dockerfile.contains("cp \"target/$TARGET/"));
        assert!(dockerfile.contains("zigbuild"));
    }
}

#[test]
fn renovate_tracks_dependencies_across_project_providers() {
    let config: Value =
        serde_json::from_str(include_str!("../renovate.json")).expect("valid Renovate JSON");
    let managers = config["enabledManagers"]
        .as_array()
        .expect("enabled managers list");
    for manager in [
        "cargo",
        "github-actions",
        "gitlabci",
        "dockerfile",
        "custom.regex",
    ] {
        assert!(
            managers.iter().any(|value| value == manager),
            "missing Renovate manager {manager}"
        );
    }

    let presets = config["extends"].as_array().expect("Renovate presets");
    assert!(
        presets
            .iter()
            .any(|value| value == "helpers:pinGitHubActionDigests")
    );

    let managers = config["customManagers"]
        .as_array()
        .expect("custom Renovate managers");
    let jenkins_manager = managers
        .iter()
        .find(|manager| {
            manager["managerFilePatterns"]
                .as_array()
                .is_some_and(|patterns| {
                    patterns
                        .iter()
                        .any(|pattern| pattern == "/(^|/)Jenkinsfile$/")
                })
        })
        .expect("Jenkinsfile Docker manager");
    assert_eq!(jenkins_manager["datasourceTemplate"], "docker");
    let match_strings = jenkins_manager["matchStrings"]
        .as_array()
        .expect("Jenkins Docker image matchers");
    assert_eq!(match_strings.len(), 3);
    assert!(match_strings.iter().any(|pattern| {
        pattern.as_str().is_some_and(|pattern| {
            pattern.contains("TOOLCHAIN_IMAGE")
                && pattern.contains("currentValue")
                && pattern.contains("currentDigest")
        })
    }));
    assert!(match_strings.iter().any(|pattern| {
        pattern.as_str().is_some_and(|pattern| {
            pattern.contains("docker run")
                && pattern.contains("currentValue")
                && pattern.contains("currentDigest")
        })
    }));
    assert!(match_strings.iter().any(|pattern| {
        pattern.as_str().is_some_and(|pattern| {
            pattern.contains("scripts/docker-run\\.sh")
                && pattern.contains("currentValue")
                && pattern.contains("currentDigest")
        })
    }));
    assert!(
        jenkins_manager["autoReplaceStringTemplate"]
            .as_str()
            .is_some_and(|template| template.contains("newDigest"))
    );

    let workflow_manager = managers
        .iter()
        .find(|manager| {
            manager["managerFilePatterns"]
                .as_array()
                .is_some_and(|patterns| {
                    patterns
                        .iter()
                        .any(|pattern| pattern == "/(^|/)\\.github/workflows/release\\.yml$/")
                })
        })
        .expect("GitHub release workflow Docker manager");
    assert_eq!(workflow_manager["datasourceTemplate"], "docker");
    let workflow_matchers = workflow_manager["matchStrings"]
        .as_array()
        .expect("workflow Docker image matchers");
    assert_eq!(workflow_matchers.len(), 2);
    assert!(
        workflow_matchers
            .iter()
            .any(|pattern| pattern.as_str().is_some_and(|pattern| {
                pattern.contains("PROJECT_IMAGE")
                    && pattern.contains("currentValue")
                    && pattern.contains("currentDigest")
            }))
    );
    assert!(
        workflow_matchers
            .iter()
            .any(|pattern| pattern.as_str().is_some_and(|pattern| {
                pattern.contains("image:")
                    && pattern.contains("currentValue")
                    && pattern.contains("currentDigest")
            }))
    );
}

#[test]
fn makefile_exposes_only_the_specified_targets() {
    let makefile = include_str!("../Makefile");
    let targets = makefile
        .lines()
        .filter(|line| !line.starts_with([' ', '\t', '#']))
        .filter_map(|line| {
            let (target, _) = line.split_once(':')?;
            if target.starts_with('.') || target.chars().any(char::is_whitespace) {
                return None;
            }
            Some(target)
        })
        .collect::<std::collections::BTreeSet<_>>();

    assert_eq!(
        targets,
        ["build", "clean", "docker", "help", "release", "test"]
            .into_iter()
            .collect(),
        "the Makefile target set must match AI.md PART 5"
    );
}

#[test]
fn docker_target_builds_both_linux_architectures_to_an_oci_archive() {
    let makefile = include_str!("../Makefile");
    let docker_readme = include_str!("../docker/README.md");

    assert!(makefile.contains("DOCKER_PLATFORMS ?= linux/amd64,linux/arm64"));
    assert!(makefile.contains("--platform $(DOCKER_PLATFORMS)"));
    assert!(
        makefile
            .contains("--output \"type=oci,dest=$(RELDIR)/$(PROJECT_NAME)-$(VERSION).oci.tar\"")
    );
    assert!(docker_readme.contains("multi-platform OCI"));
}

#[test]
fn outbound_tls_uses_only_aws_lc_with_post_quantum_preference() {
    let manifest = include_str!("../Cargo.toml");
    let main = include_str!("../src/main.rs");

    assert!(manifest.contains("rustls-tls-webpki-roots-no-provider"));
    assert!(!manifest.contains("rustls-tls-native-roots"));
    assert!(manifest.contains("aws_lc_rs"));
    assert!(manifest.contains("prefer-post-quantum"));
    assert!(!manifest.contains("ring"));
    assert!(main.contains("aws_lc_rs::default_provider()"));
    assert!(main.contains("install_default()"));
}
