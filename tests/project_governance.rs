use serde_json::Value;

#[test]
fn man_page_includes_every_visible_cli_command_and_flag() {
    use clap::CommandFactory;

    fn check_command(command: &clap::Command, path: &mut Vec<String>, manual: &str) {
        if command.get_name() == "help" {
            return;
        }
        let section = if path.is_empty() {
            "pkmgr".to_owned()
        } else {
            format!("pkmgr {}", path.join(" "))
        };
        assert!(
            manual.contains(&format!(".SS {section}\n")),
            "man page is missing command section {section}"
        );
        for argument in command
            .get_arguments()
            .filter(|argument| !argument.is_hide_set())
        {
            if let Some(long) = argument.get_long() {
                assert!(
                    manual.contains(&format!("--{long}")),
                    "man page is missing --{long} for {section}"
                );
            }
            if let Some(short) = argument.get_short() {
                assert!(
                    manual.contains(&format!("-{short}")),
                    "man page is missing -{short} for {section}"
                );
            }
        }
        for child in command.get_subcommands() {
            path.push(child.get_name().to_owned());
            check_command(child, path, manual);
            path.pop();
        }
    }

    let manual = include_str!("../src/data/man/1/pkmgr.1");
    let command = pkmgr::commands::Cli::command().version(pkmgr::core::build_info::VERSION);
    check_command(&command, &mut Vec::new(), manual);
}

#[test]
fn cargo_metadata_keeps_the_unspecified_official_site_empty() {
    let manifest = include_str!("../Cargo.toml");
    assert!(
        manifest.contains("homepage = \"\""),
        "Cargo homepage must remain empty when no official site is declared"
    );
}

#[test]
fn official_site_uses_only_the_first_site_file_line() {
    let build_script = include_str!("../build.rs");
    assert!(
        build_script.contains("site.lines().next().unwrap_or(\"\").trim()"),
        "site.txt metadata must use its first line, matching the project specification"
    );
}

#[test]
fn legacy_color_environment_variable_is_not_supported() {
    let legacy_environment_variable = "PKMGR_COLOR";
    for (file, contents) in [
        ("AUDIT.AI.md", include_str!("../AUDIT.AI.md")),
        ("README.md", include_str!("../README.md")),
        (
            "src/cores/config.rs",
            include_str!("../src/cores/config.rs"),
        ),
        ("src/ui/output.rs", include_str!("../src/ui/output.rs")),
    ] {
        assert!(
            !contents.contains(legacy_environment_variable),
            "{file} must not preserve the legacy color environment alias"
        );
    }
}

fn spec_app_reset(spec: &str) -> bool {
    let mut in_section = false;
    let mut in_fence = false;
    let mut values = Vec::new();
    for line in spec.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if line.starts_with("## ") {
            if in_section {
                break;
            }
            in_section = line.trim() == "## App reset";
            continue;
        }
        if !in_section || line.trim_start().starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once(':')
            && key.trim() == "app_reset"
        {
            values.push(value.trim().to_ascii_lowercase());
        }
    }
    let Some(value) = values.first() else {
        return false;
    };
    values.iter().all(|candidate| candidate == value)
        && pkmgr::core::boolean::parse(value) == Some(true)
}

#[test]
fn app_reset_build_setting_matches_the_user_spec_override() {
    let spec = include_str!("../SPEC.md");
    let ai_cutoff = include_str!("../AI.md")
        .lines()
        .find(|line| line.contains("**The reset cutoff** is `"))
        .and_then(|line| line.split("**The reset cutoff** is `").nth(1))
        .and_then(|value| value.get(..12))
        .expect("AI.md declares a reset cutoff");
    let spec_cutoff = spec
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            (key.trim() == "reset_cutoff").then(|| value.trim())
        })
        .unwrap_or(ai_cutoff);
    let expected_cutoff = [ai_cutoff, spec_cutoff]
        .into_iter()
        .max()
        .expect("reset cutoff candidates exist");
    assert_eq!(pkmgr::core::build_info::APP_RESET, spec_app_reset(spec));
    assert_eq!(pkmgr::core::build_info::APP_RESET_CUTOFF, expected_cutoff);
    let title_version = include_str!("../AI.md")
        .lines()
        .next()
        .and_then(|line| line.rsplit_once(" - 0.0."))
        .map(|(_, version)| version)
        .expect("AI.md title contains a specification version");
    assert_eq!(pkmgr::core::build_info::PKMGR_SPEC_VERSION, title_version);
    assert_eq!(
        pkmgr::core::build_info::APP_SPEC_RESET_CUTOFF,
        spec.lines()
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                (key.trim() == "reset_cutoff").then(|| value.trim())
            })
            .unwrap_or("")
    );
    assert_eq!(
        pkmgr::core::build_info::APP_RESET_FLOOR,
        spec.lines()
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                (key.trim() == "reset_floor").then(|| value.trim())
            })
            .unwrap_or("")
    );
}

#[test]
fn app_reset_is_gated_before_cli_startup_processing() {
    let main = include_str!("../src/main.rs");
    let startup = main
        .split_once("async fn run() -> Result<()> {")
        .expect("application startup function exists")
        .1;
    let gate = startup
        .find("startup_reset_is_skipped(&args)")
        .expect("non-work startup paths skip reset");
    let reset = startup
        .find("app_reset::run_startup_reset()")
        .expect("startup reset is invoked for work commands");
    let arguments = startup
        .find("let program_name")
        .expect("startup argument processing exists");
    assert!(
        gate < reset,
        "reset must be gated before startup processing"
    );
    assert!(reset < arguments, "work reset runs before CLI processing");
}

#[test]
fn locale_catalogs_are_stored_in_the_i18n_package() {
    let languages = [
        "ar", "be", "bn", "de", "en", "es", "fa", "fr", "it", "ja", "ko", "pl", "pt", "ru", "th",
        "uk", "zh",
    ];
    for language in languages {
        assert!(
            std::path::Path::new("src/common/i18n/locales")
                .join(format!("{language}.json"))
                .is_file(),
            "locale catalog {language} must live with the i18n package"
        );
    }
    assert!(!std::path::Path::new("src/data/locales").exists());
}

#[test]
fn binary_state_uses_only_the_current_plural_install_path_field() {
    let implementation = include_str!("../src/commands/binary.rs");
    let legacy_field = format!("\"{}_{}\"", "installed", "path");
    assert!(
        !implementation.contains(&legacy_field),
        "binary records must not read or write the legacy singular path field"
    );
}

#[test]
fn macos_release_uses_the_project_toolchain_container() {
    let workflow = include_str!("../.github/workflows/release.yml");
    assert!(workflow.contains("image: casjaysdev/rust:latest"));
    assert!(workflow.contains("options: \"--user 0:0\""));
    assert!(!workflow.contains("docker run"));
}

#[test]
fn release_installs_std_for_every_requested_target() {
    let makefile = include_str!("../Makefile");
    assert!(
        makefile.contains(
            "for target in $(TARGETS); do rustup target add --toolchain \"$(RUST_TOOLCHAIN)\" \"$$target\"; done;"
        ),
        "release builds must install each requested Rust standard library"
    );
}

#[test]
fn windows_arm64_cross_compiler_omits_unavailable_ubsan_runtime() {
    for (provider, workflow) in [
        ("Make", include_str!("../Makefile")),
        ("GitHub", include_str!("../.github/workflows/release.yml")),
        ("Gitea", include_str!("../.gitea/workflows/release.yml")),
        ("Forgejo", include_str!("../.forgejo/workflows/release.yml")),
        ("GitLab", include_str!("../.gitlab-ci.yml")),
        ("Jenkins", include_str!("../Jenkinsfile")),
    ] {
        assert!(
            workflow.contains("-fno-sanitize=undefined"),
            "{provider} must avoid an unavailable Windows UBSan runtime"
        );
    }
}

#[test]
fn release_linkage_checks_use_the_specified_llvm23_tools() {
    let makefile = include_str!("../Makefile");
    let bsd_checker = include_str!("../scripts/check-bsd-linkage.sh");
    let windows_checker = include_str!("../scripts/check-windows-linkage.sh");

    assert!(makefile.contains("llvm23-otool -L"));
    assert!(bsd_checker.contains("llvm_objdump=llvm23-objdump"));
    assert!(windows_checker.contains("llvm_objdump=${2:-llvm23-objdump}"));
    for (provider, workflow) in [
        ("GitHub", include_str!("../.github/workflows/release.yml")),
        ("Gitea", include_str!("../.gitea/workflows/release.yml")),
        ("Forgejo", include_str!("../.forgejo/workflows/release.yml")),
        ("GitLab", include_str!("../.gitlab-ci.yml")),
    ] {
        assert!(
            workflow.contains("scripts/check-bsd-linkage.sh"),
            "{provider} must use the shared BSD linkage check"
        );
        assert!(
            workflow.contains("scripts/check-windows-linkage.sh"),
            "{provider} must use the shared Windows linkage check"
        );
        assert!(
            workflow.contains("llvm23-otool -L"),
            "{provider} must use llvm23-otool"
        );
    }
    let jenkins = include_str!("../Jenkinsfile");
    assert!(jenkins.contains("scripts/check-bsd-linkage.sh"));
    assert!(jenkins.contains("scripts/check-windows-linkage.sh"));
    assert!(jenkins.contains("llvm23-otool -L"));
}

#[test]
fn every_release_provider_builds_the_pinned_toolchains_bsd_targets() {
    let targets = [
        "x86_64-unknown-freebsd",
        "aarch64-unknown-freebsd",
        "x86_64-unknown-netbsd",
    ];
    let toolchain = include_str!("../rust-toolchain.toml");
    let installer = include_str!("../packaging/installers/install.sh");

    for target in targets {
        assert!(
            toolchain.contains(target),
            "pinned toolchain must include {target}"
        );
        for (provider, workflow) in [
            ("GitHub", include_str!("../.github/workflows/release.yml")),
            ("Gitea", include_str!("../.gitea/workflows/release.yml")),
            ("Forgejo", include_str!("../.forgejo/workflows/release.yml")),
            ("GitLab", include_str!("../.gitlab-ci.yml")),
            ("Jenkins", include_str!("../Jenkinsfile")),
        ] {
            assert!(workflow.contains(target), "{provider} must build {target}");
            assert!(
                workflow.contains("scripts/build-bsd-release.sh"),
                "{provider} must use the checksummed BSD build procedure"
            );
        }
    }

    assert!(installer.contains("NetBSD*) platform=netbsd"));
    assert!(installer.contains("\"$platform\" == netbsd && \"$arch\" != amd64"));
    assert!(include_str!("../Cargo.toml").contains("crossterm = \"0.29\""));
}

#[test]
fn every_ci_provider_builds_and_checks_each_supported_bsd_target() {
    let targets = [
        "x86_64-unknown-freebsd",
        "aarch64-unknown-freebsd",
        "x86_64-unknown-netbsd",
    ];
    let jobs = [
        (
            "GitHub",
            include_str!("../.github/workflows/ci.yml"),
            "bsd-build:",
            "\n  secret-scan:",
        ),
        (
            "Gitea",
            include_str!("../.gitea/workflows/ci.yml"),
            "bsd-build:",
            "\n  secret-scan:",
        ),
        (
            "Forgejo",
            include_str!("../.forgejo/workflows/ci.yml"),
            "bsd-build:",
            "\n  secret-scan:",
        ),
        (
            "GitLab",
            include_str!("../.gitlab-ci.yml"),
            "bsd-build:",
            "\nsecret-scan:",
        ),
        (
            "Jenkins",
            include_str!("../Jenkinsfile"),
            "stage('Build BSD targets')",
            "stage('Security')",
        ),
    ];

    for (provider, workflow, start, end) in jobs {
        let job = workflow
            .split_once(start)
            .unwrap_or_else(|| panic!("{provider} CI must define a BSD build matrix"))
            .1
            .split_once(end)
            .unwrap_or_else(|| panic!("{provider} BSD CI job must end before the next stage"))
            .0;
        for target in targets {
            assert!(job.contains(target), "{provider} CI must build {target}");
        }
        assert!(
            job.contains("scripts/build-bsd-release.sh"),
            "{provider} CI must use and verify the checksummed BSD build procedure"
        );
    }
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
            .split_once("FROM alpine@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e")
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
        [
            "build", "clean", "docker", "help", "lint", "release", "test"
        ]
        .into_iter()
        .collect(),
        "the Makefile target set must match AI.md PART 5"
    );
}

#[test]
fn windows_build_output_keeps_its_exe_suffix() {
    let makefile = include_str!("../Makefile");

    assert!(makefile.contains("case \"$(TARGET)\" in *-windows-*)"));
    assert!(makefile.contains("binary=\"$$binary.exe\""));
    assert!(makefile.contains("$(CARGO_TARGET)/$(TARGET)/debug/$$binary"));
    assert!(makefile.contains("$(BINDIR)/$$binary"));
}

#[test]
fn macos_local_build_uses_zig() {
    let makefile = include_str!("../Makefile");
    let build = makefile
        .split_once("\nbuild:\n")
        .expect("Makefile must have a build target")
        .1
        .split_once("\ntest: lint\n")
        .expect("build target ends before test")
        .0;

    assert!(build.contains("*-apple-darwin"));
    assert!(build.contains("cargo zigbuild --target"));
    assert!(build.contains("cargo build --target"));
}

#[test]
fn docker_target_loads_the_local_platform_image() {
    let makefile = include_str!("../Makefile");
    let docker_readme = include_str!("../docker/README.md");

    let docker_target = makefile
        .split_once("\ndocker:\n")
        .expect("Makefile must have a docker target")
        .1
        .split_once("\nclean:\n")
        .expect("docker target ends before clean")
        .0;
    assert!(docker_target.contains("docker buildx build --load"));
    assert!(!docker_target.contains("--platform"));
    assert!(!docker_target.contains("--output"));
    assert!(docker_readme.contains("builds the local platform and loads"));
    assert!(!docker_readme.contains("multi-platform OCI"));
}

#[test]
fn docker_build_context_includes_the_ai_spec_version_source() {
    let dockerignore = include_str!("../.dockerignore");
    assert!(
        dockerignore.lines().any(|line| line.trim() == "!AI.md"),
        "the Docker build context must include AI.md for specification-version metadata"
    );
    assert!(
        dockerignore.lines().any(|line| line.trim() == "!SPEC.md"),
        "Docker builds must include SPEC.md for the build-time reset setting"
    );
}

#[test]
fn container_workflows_publish_multi_platform_images() {
    let github = std::fs::read_to_string(".github/workflows/docker.yml");
    let gitea = std::fs::read_to_string(".gitea/workflows/docker.yml");
    let forgejo = std::fs::read_to_string(".forgejo/workflows/docker.yml");
    let gitlab = include_str!("../.gitlab-ci.yml");
    let jenkins = include_str!("../Jenkinsfile");

    for (provider, workflow) in [("GitHub", github), ("Gitea", gitea), ("Forgejo", forgejo)] {
        let workflow = workflow.unwrap_or_else(|_| panic!("{provider} Docker workflow must exist"));
        assert!(
            workflow.contains("branches: [main]"),
            "{provider} must publish main images"
        );
        assert!(
            workflow.contains("'[vV][0-9]*'"),
            "{provider} must accept v/V version tags"
        );
        assert!(
            workflow.contains("'*-beta'"),
            "{provider} must accept beta tags"
        );
        assert!(
            workflow.contains("platforms: linux/amd64,linux/arm64"),
            "{provider} must publish both Linux architectures"
        );
        assert!(
            workflow.contains("push: true"),
            "{provider} must push its image"
        );
        assert!(
            workflow.contains("PROJECT_ORG=${{ github.repository_owner }}")
                && workflow.contains("PROJECT_NAME=${{ github.event.repository.name }}"),
            "{provider} main and devel builds must pass required Docker identity arguments"
        );
        assert!(
            workflow.contains("type=raw,value=latest") || workflow.contains(":latest"),
            "{provider} stable releases must publish latest"
        );
        assert!(
            workflow.contains("DOCKER_USERNAME") && workflow.contains("DOCKER_TOKEN"),
            "{provider} must support the optional third-party registry"
        );
        assert!(
            workflow.contains("github.server_url == 'https://github.com' && secrets.GITHUB_TOKEN")
                && workflow.contains(
                    "github.server_url != 'https://github.com' && vars.PKG_REGISTRY_USER"
                ),
            "{provider} must select only the credential supported by its registry"
        );
        assert!(
            !workflow.contains("secrets.PKG_REGISTRY_TOKEN || secrets.GITHUB_TOKEN"),
            "{provider} must not fall back to the GitHub job token"
        );
    }

    assert!(
        gitlab.contains("docker buildx build")
            && gitlab.contains("--platform \"linux/amd64,linux/arm64\" --push")
    );
    assert!(
        gitlab.contains("--build-arg PROJECT_ORG=\"$CI_PROJECT_NAMESPACE\"")
            && gitlab.contains("--build-arg PROJECT_NAME=\"$CI_PROJECT_NAME\"")
    );
    assert!(
        gitlab.contains("$CI_REGISTRY_IMAGE:$VERSION")
            || gitlab.contains("$CI_REGISTRY_IMAGE:$COMMIT_ID")
    );
    assert!(gitlab.contains("if: '$CI_COMMIT_TAG =~ /-beta$/'"));
    assert!(gitlab.contains("Only documentation changed; skipping image publication."));
    assert!(
        jenkins.contains("docker buildx build")
            && jenkins.contains("--platform \"linux/amd64,linux/arm64\" --push")
    );
    assert!(
        jenkins.contains("--build-arg PROJECT_ORG=\"$PROJECT_ORG\"")
            && jenkins.contains("--build-arg PROJECT_NAME=\"$PROJECT_NAME\"")
    );
    assert!(jenkins.contains("REGISTRY"));
    assert!(jenkins.contains("JENKINS_PACKAGE_CREDENTIAL_ID"));
    assert!(jenkins.contains("credentialsId: 'DOCKER_TOKEN'"));
    assert!(
        jenkins.contains("docker login \"$REGISTRY_HOST\" -u \"$PROJECT_ORG\" --password-stdin")
    );
    assert!(jenkins.contains("GIT_PREVIOUS_COMMIT"));
    assert!(jenkins.contains(".*-beta"));
    assert!(jenkins.contains("Only documentation changed; skipping image publication."));
    assert!(jenkins.contains("DOCKER_TOKEN"));
}

#[test]
fn every_provider_runs_the_complete_test_suite_without_fail_fast() {
    for (provider, config) in [
        ("Makefile", include_str!("../Makefile")),
        ("GitHub", include_str!("../.github/workflows/ci.yml")),
        ("Gitea", include_str!("../.gitea/workflows/ci.yml")),
        ("Forgejo", include_str!("../.forgejo/workflows/ci.yml")),
        ("GitLab", include_str!("../.gitlab-ci.yml")),
        ("Jenkins", include_str!("../Jenkinsfile")),
    ] {
        assert!(
            config.contains("cargo test --workspace --all-features --no-fail-fast"),
            "{provider} must run all workspace tests without fail-fast"
        );
        assert!(
            config.contains("cargo about generate --locked --all-features"),
            "{provider} must check license attribution with all features"
        );
    }
}

#[test]
fn every_provider_uses_fresh_base_images_for_security_scans() {
    for (provider, workflow) in [
        ("GitHub", include_str!("../.github/workflows/ci.yml")),
        ("Gitea", include_str!("../.gitea/workflows/ci.yml")),
        ("Forgejo", include_str!("../.forgejo/workflows/ci.yml")),
        ("GitLab", include_str!("../.gitlab-ci.yml")),
        ("Jenkins", include_str!("../Jenkinsfile")),
    ] {
        let scan = if provider == "Jenkins" {
            workflow
                .split("Container Image Scan")
                .nth(1)
                .unwrap_or_else(|| panic!("{provider} must define a container image scan stage"))
        } else {
            workflow
                .split("image-scan")
                .nth(1)
                .unwrap_or_else(|| panic!("{provider} must define an image-scan job"))
        };
        let scan_marker = if provider == "Jenkins" {
            "aquasec/trivy"
        } else if provider == "GitHub" {
            "aquasecurity/trivy-action"
        } else {
            "Scan image"
        };
        let build = scan
            .split(scan_marker)
            .next()
            .unwrap_or_else(|| panic!("{provider} image-scan job must build before scanning"));
        let fresh_build = if provider == "Gitea" {
            build.contains("pull: true") && build.contains("no-cache: true")
        } else {
            build.contains("--pull") && build.contains("--no-cache")
        };
        assert!(
            fresh_build,
            "{provider} image-scan build must pull base images and disable cache"
        );
        if provider == "GitHub" {
            assert!(
                scan.contains("--build-arg PROJECT_ORG=")
                    && scan.contains("--build-arg PROJECT_NAME="),
                "GitHub image scan must pass required Docker build arguments"
            );
            assert!(
                scan.contains("image-ref: scan-target:ci"),
                "GitHub Trivy must scan the locally built image"
            );
            assert!(
                scan.contains("severity: CRITICAL,HIGH") && scan.contains("exit-code: '1'"),
                "GitHub Trivy must fail on high and critical findings"
            );
        }
    }
}

#[test]
fn root_container_workflows_keep_outputs_removable_by_the_runner() {
    for (provider, workflow) in [
        ("GitHub", include_str!("../.github/workflows/ci.yml")),
        ("Gitea", include_str!("../.gitea/workflows/ci.yml")),
        ("Forgejo", include_str!("../.forgejo/workflows/ci.yml")),
    ] {
        assert!(
            workflow.contains("CARGO_TARGET_DIR: /tmp/pkmgr-cargo-target"),
            "{provider} CI must keep Cargo output outside the mounted workspace"
        );
    }

    for (provider, workflow) in [
        ("GitHub", include_str!("../.github/workflows/release.yml")),
        ("Gitea", include_str!("../.gitea/workflows/release.yml")),
        ("Forgejo", include_str!("../.forgejo/workflows/release.yml")),
    ] {
        assert!(
            workflow.contains("CARGO_TARGET_DIR: /tmp/pkmgr-cargo-target")
                && workflow.contains("$CARGO_TARGET_DIR/${{ matrix.target }}/release/$BIN")
                && workflow.contains("chown -R \"$workspace_owner\" \"$PWD/binaries\""),
            "{provider} release jobs must restore ownership of mounted artifacts"
        );
        assert!(
            workflow.contains("Restore downloaded artifact ownership")
                && workflow.contains("if: always()"),
            "{provider} release jobs must restore downloaded artifact ownership on failure"
        );
    }
}

#[test]
fn toolchain_docker_commands_preserve_requested_build_metadata() {
    let makefile = include_str!("../Makefile");
    let docker_runner = include_str!("../scripts/docker-run.sh");

    assert!(
        makefile.contains("--entrypoint \"\""),
        "Makefile toolchain containers must not replace the requested VERSION"
    );
    assert!(
        docker_runner.contains("--entrypoint \"\"")
            && docker_runner.contains("== casjaysdev/rust:*"),
        "docker-run must bypass the entrypoint for the Rust toolchain image"
    );
}

#[test]
fn docker_runner_toolchain_bootstrap_bypasses_image_entrypoint() {
    let docker_runner = include_str!("../scripts/docker-run.sh");
    let bootstrap = docker_runner
        .split_once("if [[ -z \"$toolchain_path\" ]]; then")
        .and_then(|(_, rest)| rest.split_once("\ndocker_args=()"))
        .map(|(bootstrap, _)| bootstrap)
        .expect("docker-run must have an explicit toolchain bootstrap block");

    assert!(
        bootstrap.contains("--entrypoint \"\""),
        "toolchain bootstrap must bypass the image entrypoint for non-root execution"
    );
}

#[test]
fn every_provider_names_the_static_target_for_release_path_remapping() {
    for (provider, config) in [
        ("GitHub", include_str!("../.github/workflows/ci.yml")),
        ("Gitea", include_str!("../.gitea/workflows/ci.yml")),
        ("Forgejo", include_str!("../.forgejo/workflows/ci.yml")),
        ("GitLab", include_str!("../.gitlab-ci.yml")),
        ("Jenkins", include_str!("../Jenkinsfile")),
    ] {
        assert!(
            config.lines().any(|line| {
                line.contains("cargo --config .cargo/release-paths.toml")
                    && line.contains("build --release")
                    && line.contains("--target x86_64-unknown-linux-musl")
            }),
            "{provider} release-path build must name its static target"
        );
    }
}

#[test]
fn release_path_config_sets_static_link_flags_for_every_static_target() {
    let config = include_str!("../.cargo/release-paths.toml");
    for target in [
        "x86_64-unknown-linux-musl",
        "aarch64-unknown-linux-musl",
        "x86_64-pc-windows-gnu",
        "aarch64-pc-windows-gnullvm",
    ] {
        let target_config =
            format!("[target.{target}]\nrustflags = [\"-C\", \"target-feature=+crt-static\"]");
        assert!(
            config.contains(&target_config),
            "release-path config must statically link {target}"
        );
    }
}

#[test]
fn outbound_tls_uses_only_aws_lc_and_default_hybrid_preference() {
    let manifest = include_str!("../Cargo.toml");
    let main = include_str!("../src/main.rs");
    let client = include_str!("../src/utils/http_client.rs");
    let download = include_str!("../src/utils/download.rs");
    let binaries = include_str!("../src/binaries/mod.rs");

    assert!(manifest.contains("version = \"0.12\""));
    assert!(manifest.contains("rustls-tls-webpki-roots-no-provider"));
    assert!(manifest.contains("webpki-roots"));
    assert!(client.contains("Client::builder()"));
    for source in [main, download, binaries] {
        assert!(!source.contains("Client::new"));
        assert!(!source.contains("Client::builder"));
    }
    assert!(!manifest.contains("rustls-tls-native-roots"));
    assert!(manifest.contains("aws_lc_rs"));
    assert!(!manifest.contains("prefer-post-quantum"));
    assert!(!manifest.contains("ring"));
    assert!(main.contains("aws_lc_rs::default_provider()"));
    assert!(main.contains("install_default()"));
}

#[test]
fn project_and_binary_license_contract_matches_the_specification() {
    let manifest = include_str!("../Cargo.toml");
    let readme = include_str!("../README.md");
    let license = include_str!("../LICENSE.md");
    let about_template = include_str!("../about.hbs");
    let deny_config = include_str!("../deny.toml");
    let about_config = include_str!("../about.toml");

    assert!(manifest.contains("license = \"MIT\""));
    assert!(!deny_config.contains("\"OpenSSL\""));
    assert!(!about_config.contains("\"OpenSSL\""));
    assert!(readme.contains(
        "https://img.shields.io/badge/license-MIT%20source%20%7C%20GPL--3.0%20binaries-blue.svg"
    ));
    for license in [
        "MIT",
        "BSD-2-Clause",
        "BSD-3-Clause",
        "Apache-2.0",
        "Apache-2.0 WITH LLVM-exception",
        "ISC",
        "MPL-2.0",
        "Zlib",
        "BSL-1.0",
        "Unicode-DFS-2016",
        "Unicode-3.0",
        "CC0-1.0",
        "Unlicense",
        "LGPL-2.1-only",
        "LGPL-2.1-or-later",
        "LGPL-3.0-only",
        "LGPL-3.0-or-later",
        "GPL-2.0-or-later",
        "GPL-3.0-only",
        "GPL-3.0-or-later",
    ] {
        let license_id = format!("\"{license}\"");
        assert!(deny_config.contains(&license_id));
        assert!(about_config.contains(&license_id));
    }
    assert!(readme.contains("source code is available under the MIT License"));
    assert!(readme.contains("Built binaries and\npackages are distributed under GPL-3.0-or-later"));
    for section in [
        "# 1. Source Code",
        "# 2. Built Binaries",
        "# 3. Attributions",
    ] {
        assert!(license.contains(section), "LICENSE.md is missing {section}");
    }
    assert!(license.contains("GNU GENERAL PUBLIC LICENSE"));
    assert!(license.contains("GPL-3.0-or-later"));
    assert!(license.contains("<!-- END GENERATED: third-party crate attributions -->"));
    assert!(about_template.contains("Generated by cargo-about from Cargo.lock"));
    assert!(about_template.contains("# Third-Party Crate Attributions"));

    for (provider, config) in [
        ("Makefile", include_str!("../Makefile")),
        ("GitHub CI", include_str!("../.github/workflows/ci.yml")),
        ("Gitea CI", include_str!("../.gitea/workflows/ci.yml")),
        ("Forgejo CI", include_str!("../.forgejo/workflows/ci.yml")),
        (
            "GitHub Docker",
            include_str!("../.github/workflows/docker.yml"),
        ),
        (
            "Gitea Docker",
            include_str!("../.gitea/workflows/docker.yml"),
        ),
        (
            "Forgejo Docker",
            include_str!("../.forgejo/workflows/docker.yml"),
        ),
        ("GitLab", include_str!("../.gitlab-ci.yml")),
        ("Jenkins", include_str!("../Jenkinsfile")),
    ] {
        if provider == "GitHub CI" {
            continue;
        }
        assert!(
            config.contains("DISTRIBUTION_LICENSE")
                && config.contains("org.opencontainers.image.licenses"),
            "{provider} must publish the binary distribution license"
        );
    }
}

#[test]
fn every_release_provider_names_the_distribution_license_in_release_notes() {
    for (provider, config) in [
        ("GitHub", include_str!("../.github/workflows/release.yml")),
        ("Gitea", include_str!("../.gitea/workflows/release.yml")),
        ("Forgejo", include_str!("../.forgejo/workflows/release.yml")),
        ("GitLab", include_str!("../.gitlab-ci.yml")),
        ("Jenkins", include_str!("../Jenkinsfile")),
    ] {
        assert!(
            config.contains("Distribution license: %s")
                && (config.contains("body_path: binaries/release-notes.txt")
                    || config.contains("release-notes.txt")),
            "{provider} release notes must name the distribution license"
        );
    }
}
