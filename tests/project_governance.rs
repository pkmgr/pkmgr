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
