pipeline {
    agent any
    options {
        disableConcurrentBuilds()
        timeout(time: 90, unit: 'MINUTES')
    }
    environment {
        TOOLCHAIN_IMAGE = 'casjaysdev/rust:latest'
        PROJECT_IMAGE = 'casjaysdev/rust:latest'
        REGISTRY = 'ghcr.io'
        PROJECT_ORG = 'pkmgr'
        JENKINS_PACKAGE_CREDENTIAL_ID = 'github-package-token'
        JENKINS_RELEASE_CREDENTIAL_ID = 'github-release-token'
    }
    stages {
        stage('Prepare project temp paths') {
            steps {
                script {
                    def projectOrg = sh(script: "sed -n 's/^project_org:[[:space:]]*//p' IDEA.md | head -n 1", returnStdout: true).trim()
                    def internalName = sh(script: "sed -n 's/^internal_name:[[:space:]]*//p' IDEA.md | head -n 1", returnStdout: true).trim()
                    def tempRoot = env.TMPDIR?.trim() ?: "${env.HOME}/.local/tmp"
                    env.PROJECT_TMP_DIR = "${tempRoot}/${projectOrg}/${internalName}"
                    env.CARGO_TARGET_DIR = "${env.PROJECT_TMP_DIR}/rust/target"
                    sh 'mkdir -p "$PROJECT_TMP_DIR/rust/cargo/registry" "$PROJECT_TMP_DIR/rust/cargo/git" "$PROJECT_TMP_DIR/rust/rustup" "$PROJECT_TMP_DIR/rust/sccache" "$CARGO_TARGET_DIR"'
                }
            }
        }
        stage('Lint') {
            when { not { triggeredBy 'TimerTrigger' } }
            steps {
                sh '"$PWD/scripts/docker-run.sh" --rm -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" cargo fmt --all -- --check'
                sh '"$PWD/scripts/docker-run.sh" --rm -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" cargo clippy --workspace --all-targets --all-features -- -D warnings'
            }
        }
        stage('Test') {
            when { not { triggeredBy 'TimerTrigger' } }
            steps {
                sh '"$PWD/scripts/docker-run.sh" --rm -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" cargo test --workspace --all-features --no-fail-fast'
                sh '"$PWD/scripts/docker-run.sh" --rm -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" cargo llvm-cov --workspace --all-features --fail-under-lines 60'
            }
        }
        stage('Build') {
            when { not { triggeredBy 'TimerTrigger' } }
            steps {
                sh '''BUILD_EPOCH="$(date -u +%s)"
                VERSION="$(git rev-parse --short=7 HEAD)"
                COMMIT_ID="$(git rev-parse --short=7 HEAD)"
                if [ -n "$TAG_NAME" ]; then VERSION="${TAG_NAME#[vV]}"; fi
                "$PWD/scripts/docker-run.sh" --rm -e VERSION="$VERSION" -e COMMIT_ID="$COMMIT_ID" -e BUILD_EPOCH="$BUILD_EPOCH" -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" cargo --config .cargo/release-paths.toml build --release --target x86_64-unknown-linux-musl'''
            }
        }
        stage('Build BSD targets') {
            when { not { triggeredBy 'TimerTrigger' } }
            matrix {
                axes {
                    axis {
                        name 'BSD_TARGET'
                        values 'x86_64-unknown-freebsd', 'aarch64-unknown-freebsd', 'x86_64-unknown-netbsd'
                    }
                }
                stages {
                    stage('Build BSD release target and verify linkage') {
                        steps {
                            sh '''BUILD_EPOCH="$(date -u +%s)"
                            VERSION="$(git rev-parse --short=7 HEAD)"
                            COMMIT_ID="$(git rev-parse --short=7 HEAD)"
                            if [ -n "$TAG_NAME" ]; then VERSION="${TAG_NAME#[vV]}"; fi
                            "$PWD/scripts/docker-run.sh" --rm -e VERSION="$VERSION" -e COMMIT_ID="$COMMIT_ID" -e BUILD_EPOCH="$BUILD_EPOCH" -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" bash scripts/build-bsd-release.sh "$BSD_TARGET" "$VERSION" "$COMMIT_ID" "$BUILD_EPOCH"'''
                        }
                    }
                }
            }
        }
        stage('Security') {
            parallel {
                stage('Secret Scan') {
                    steps {
                        sh '''if [ -n "$CHANGE_TARGET" ]; then
                          BASE="$(git merge-base "origin/$CHANGE_TARGET" HEAD)"
                          "$PWD/scripts/docker-run.sh" --rm -v "$PWD:/repo" trufflesecurity/trufflehog:latest@sha256:9c7a8325d43a4af2960d3f21d61a08981d8a1bf0542e007efa2e47097e386452 git file:///repo --since-commit "$BASE" --results=verified,unknown --exclude-paths=.github/trufflehog-exclude.txt --fail
                        else
                          "$PWD/scripts/docker-run.sh" --rm -v "$PWD:/repo" trufflesecurity/trufflehog:latest@sha256:9c7a8325d43a4af2960d3f21d61a08981d8a1bf0542e007efa2e47097e386452 git file:///repo --results=verified --exclude-paths=.github/trufflehog-exclude.txt --fail
                        fi'''
                    }
                }
                stage('Workflow Policy') {
                    steps {
                        sh '''set -eu
                        test -f .github/trufflehog-exclude.txt
                        bad=$(grep -RnE '^[[:space:]]*uses:' .github/ .gitea/ .forgejo/ 2>/dev/null | grep -v 'docker://' | grep -vE '@[0-9a-f]{40}([[:space:]]|$)' || true)
                        if [ -n "$bad" ]; then echo 'ERROR: unpinned actions found (must be 40-character SHAs)'; echo "$bad"; exit 1; fi
                        if grep -RhnE -- '^[[:space:]]*pull_request_target:' .github/workflows/ .gitea/workflows/ .forgejo/workflows/ 2>/dev/null; then echo 'ERROR: pull_request_target is forbidden'; exit 1; fi
                        python3 - <<'PY'
import pathlib
import re
import json
import os
import subprocess
import sys

roots = [pathlib.Path(path) for path in (
    ".github", ".gitea", ".forgejo", ".gitlab-ci.yml",
    "Jenkinsfile", "docker",
)]
files = sorted({
    file for root in roots
    if root.exists()
    for file in ([root] if root.is_file() else root.rglob("*"))
    if file.is_file()
})
refs = []
compose_files = {
    file for file in files
    if re.fullmatch(r"(?:docker-)?compose(?:[-.][^/]+)?\\.ya?ml", file.name)
}
for file in compose_files:
    compose_env = os.environ.copy()
    if not compose_env.get("PROJECT_TMP_DIR"):
        temp_root = compose_env.get("TMPDIR") or str(pathlib.Path.home() / ".local" / "tmp")
        compose_env["PROJECT_TMP_DIR"] = str(pathlib.Path(temp_root) / "pkmgr" / "pkmgr")
    compose_env.setdefault("PROJECT_IMAGE", "casjaysdev/rust:latest")
    result = subprocess.run(
        ["docker", "compose", "--file", str(file), "config", "--format", "json"],
        capture_output=True, text=True, check=False, env=compose_env,
    )
    if result.returncode != 0:
        print(f"ERROR: cannot normalize Compose file {file}: {result.stderr}")
        sys.exit(1)
    config = json.loads(result.stdout)
    services = config.get("services", {}).values()
    built_images = {
        service["image"]
        for service in services
        if "build" in service and service.get("image")
    }
    for service in config.get("services", {}).values():
        image = service.get("image")
        if "build" not in service and image and image not in built_images:
            refs.append((file, 1, image))
for file in files:
    if file in compose_files:
        continue
    if file.name.lower() == "jenkinsfile":
        for number, line in enumerate(file.read_text(errors="replace").splitlines(), 1):
            match = re.search(r"docker\\.image\\(['\\\"]([^'\\\"]+)['\\\"]\\)", line)
            if match:
                refs.append((file, number, match.group(1)))
        continue
    if file.suffix.lower() in {".yml", ".yaml"}:
        in_gitlab_services = False
        services_indent = -1
        for number, line in enumerate(file.read_text(errors="replace").splitlines(), 1):
            stripped = line.strip()
            indentation = len(line) - len(line.lstrip())
            if file.name == ".gitlab-ci.yml":
                if re.match(r"^\\s*services:\\s*(?:#.*)?$", line):
                    in_gitlab_services = True
                    services_indent = indentation
                    continue
                if in_gitlab_services and stripped and indentation <= services_indent:
                    in_gitlab_services = False
            match = re.match(r"^\\s*image:\\s*([^\\s,#]+)", line)
            if match:
                refs.append((file, number, match.group(1).strip("'\\\"")))
            if file.name == ".gitlab-ci.yml" and in_gitlab_services:
                match = re.match(r"^\\s*-\\s*name:\\s*([^\\s,#]+)", line)
                if match:
                    refs.append((file, number, match.group(1).strip("'\\\"")))
            match = re.match(r"^\\s*-\\s*uses:\\s*docker:" + r"//([^\\s#]+)", line)
            if match:
                refs.append((file, number, match.group(1).strip("'\\\"")))
        continue
    if not (
        file.name.lower() == "dockerfile"
        or file.name.lower().startswith("dockerfile.")
        or file.name.lower().endswith(".dockerfile")
    ):
        continue
    stage_names = set()
    for number, line in enumerate(file.read_text(errors="replace").splitlines(), 1):
        stripped = line.strip()
        if not re.match(r"(?i)^FROM\\s", stripped):
            continue
        parts = stripped.split()
        parts = [part for part in parts[1:] if not part.startswith("--")]
        if not parts:
            continue
        ref = parts[0].strip("'\\\"")
        if ref.lower() != "scratch" and ref.lower() not in stage_names:
            refs.append((file, number, ref))
        if "as" in [part.lower() for part in parts]:
            index = [part.lower() for part in parts].index("as")
            if index + 1 < len(parts):
                stage_names.add(parts[index + 1].lower())

bad = []
for file, number, ref in refs:
    allowed = ref == "casjaysdev/rust:latest"
    if not allowed and not re.search(r"@sha256:[0-9a-fA-F]{64}$", ref):
        bad.append(f"{file}:{number}: {ref}")
if bad:
    print("ERROR: pulled container images must use immutable sha256 digests:")
    print("\\n".join(bad))
    sys.exit(1)
PY'''
                    }
                }
                stage('Rust Dependency Audit') {
                    steps {
                        sh '"$PWD/scripts/docker-run.sh" --rm -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" cargo audit'
                    }
                }
                stage('License and Attribution Checks') {
                    steps {
                        sh '''#!/bin/bash
                        set -euo pipefail
                        PROJECT_ORG="$(sed -n 's/^project_org:[[:space:]]*//p' IDEA.md | head -n 1)"
                        INTERNAL_NAME="$(sed -n 's/^internal_name:[[:space:]]*//p' IDEA.md | head -n 1)"
                        project_tmp_root="${TMPDIR:-$HOME/.local/tmp}/$PROJECT_ORG/$INTERNAL_NAME"
                        mkdir -p "$project_tmp_root/runs"
                        run_dir="$(mktemp -d "$project_tmp_root/runs/license-XXXXXX")"
                        trap 'rm -r -- "$run_dir"' EXIT
                        "$PWD/scripts/docker-run.sh" --rm -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" cargo deny check licenses advisories bans sources
                        "$PWD/scripts/docker-run.sh" --rm -v "$PWD:/work" -v "$run_dir:/ci-tmp" -w /work "$TOOLCHAIN_IMAGE" cargo about generate --locked --all-features about.hbs --output-file /ci-tmp/licenses.generated.md
                        sed -n '/^<!-- Generated by cargo-about from Cargo.lock — do not edit by hand -->$/,/^<!-- END GENERATED: third-party crate attributions -->$/p' LICENSE.md > "$run_dir/licenses.committed.md"
                        python3 scripts/normalize_license_diff.py "$run_dir/licenses.generated.md" "$run_dir/licenses.committed.md"
                        PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tests -p 'test_*.py'
                        diff -u "$run_dir/licenses.generated.md" "$run_dir/licenses.committed.md"'''
                    }
                }
                stage('Container Image Scan') {
                    steps {
                        sh '''PROJECT_NAME="$(git remote get-url origin | awk -F '[:/]' '{ name = $NF; sub(/[.]git$/, "", name); print name }')"
                        IMAGE_NAME="${PROJECT_NAME}:ci"
                        BUILD_EPOCH="$(date -u +%s)"
                        BUILD_DATE="$(date -u -d "@$BUILD_EPOCH" +%Y-%m-%dT%H:%M:%SZ)"
                        PROJECT_ORG="$(git remote get-url origin | awk -F '[:/]' '{ print $(NF - 1) }')"
                        PROJECT_NAME="$(git remote get-url origin | awk -F '[:/]' '{ name = $NF; sub(/[.]git$/, "", name); print name }')"
                        VERSION="$(git rev-parse --short=7 HEAD)"
                        DISTRIBUTION_LICENSE="$(sed -n 's/^distribution_license:[[:space:]]*//p' IDEA.md | head -n 1)"
                        if [ -z "$DISTRIBUTION_LICENSE" ]; then DISTRIBUTION_LICENSE=GPL-3.0-or-later; fi
                        docker buildx build --pull --no-cache --load --platform linux/amd64 \
                          --annotation "manifest:maintainer=$PROJECT_ORG" \
                          --annotation "manifest:org.opencontainers.image.vendor=$PROJECT_ORG" \
                          --annotation "manifest:org.opencontainers.image.authors=$PROJECT_ORG" \
                          --annotation "manifest:org.opencontainers.image.title=$PROJECT_NAME" \
                          --annotation "manifest:org.opencontainers.image.base.name=$PROJECT_NAME" \
                          --annotation "manifest:org.opencontainers.image.description=Containerized version of $PROJECT_NAME" \
                          --annotation "manifest:org.opencontainers.image.url=$GIT_URL" \
                          --annotation "manifest:org.opencontainers.image.source=$GIT_URL" \
                          --annotation "manifest:org.opencontainers.image.documentation=$GIT_URL" \
                          --annotation "manifest:org.opencontainers.image.vcs-type=Git" \
                          --annotation "manifest:com.github.containers.toolbox=false" \
                          --annotation "manifest:org.opencontainers.image.licenses=$DISTRIBUTION_LICENSE" \
                          --annotation "manifest:org.opencontainers.image.created=$BUILD_DATE" \
                          --annotation "manifest:org.opencontainers.image.version=$VERSION" \
                          --annotation "manifest:org.opencontainers.image.schema-version=$VERSION" \
                          --annotation "manifest:org.opencontainers.image.revision=$(git rev-parse --short=7 HEAD)" \
                          --build-arg PROJECT_ORG="$PROJECT_ORG" \
                          --build-arg PROJECT_NAME="$PROJECT_NAME" \
                          --build-arg VERSION="$VERSION" \
                          --build-arg BUILD_EPOCH="$BUILD_EPOCH" \
                          --build-arg BUILD_DATE="$BUILD_DATE" \
                          -t "$IMAGE_NAME" -f docker/Dockerfile .
                        "$PWD/scripts/docker-run.sh" --rm -v /var/run/docker.sock:/var/run/docker.sock aquasec/trivy:0.70.0@sha256:be1190afcb28352bfddc4ddeb71470835d16462af68d310f9f4bca710961a41e image --exit-code 1 --severity CRITICAL,HIGH "$IMAGE_NAME"'''
                    }
                }
            }
        }
        stage('Docker') {
            when {
                anyOf {
                    branch 'main'
                    expression { env.TAG_NAME ==~ /([vV]?[0-9].*|.*-beta)/ }
                }
            }
            steps {
                script {
                    withCredentials([string(credentialsId: env.JENKINS_PACKAGE_CREDENTIAL_ID, variable: 'REGISTRY_TOKEN')]) {
                        def publish = {
                            sh '''#!/usr/bin/env bash
                        set -euo pipefail
                        if [ "${BRANCH_NAME:-}" = main ] && [ -n "${GIT_PREVIOUS_COMMIT:-}" ]; then
                          changed="$(git diff --name-only "$GIT_PREVIOUS_COMMIT" HEAD)"
                          if [ -n "$changed" ] && ! printf '%s\\n' "$changed" | grep -qvE '(^docs/|\\.md$)'; then
                            echo 'Only documentation changed; skipping image publication.'
                            exit 0
                          fi
                        fi
                        REGISTRY_HOST="${REGISTRY:?REGISTRY must name the primary registry host}"
                        PROJECT_NAME="$(git remote get-url origin | awk -F '[:/]' '{ name = $NF; sub(/[.]git$/, "", name); print name }')"
                        IMAGE="${REGISTRY_HOST}/${PROJECT_ORG}/${PROJECT_NAME,,}"
                        COMMIT_ID="$(git rev-parse --short=7 HEAD)"
                        VERSION="$COMMIT_ID"
                        DISTRIBUTION_LICENSE="$(sed -n 's/^distribution_license:[[:space:]]*//p' IDEA.md | head -n 1)"
                        if [ -z "$DISTRIBUTION_LICENSE" ]; then DISTRIBUTION_LICENSE=GPL-3.0-or-later; fi
                        TAGS=("$IMAGE:$COMMIT_ID")
                        if [ -n "${TAG_NAME:-}" ]; then
                          VERSION="${TAG_NAME#[vV]}"
                          if [[ "$TAG_NAME" == *-beta ]]; then
                            TAGS+=("$IMAGE:beta")
                          else
                            TAGS+=("$IMAGE:$VERSION" "$IMAGE:latest" "$IMAGE:$(date -u +%y%m)")
                          fi
                        fi
                        BUILD_EPOCH="$(date -u +%s)"
                        BUILD_DATE="$(date -u -d "@$BUILD_EPOCH" +%Y-%m-%dT%H:%M:%SZ)"
                        printf '%s' "$REGISTRY_TOKEN" | docker login "$REGISTRY_HOST" -u "$PROJECT_ORG" --password-stdin
                        docker buildx create --name pkmgr-publish --use || docker buildx use pkmgr-publish
                        args=(--platform "linux/amd64,linux/arm64" --push --file docker/Dockerfile
                          --annotation "manifest:org.opencontainers.image.licenses=$DISTRIBUTION_LICENSE"
                          --build-arg PROJECT_ORG="$PROJECT_ORG" --build-arg PROJECT_NAME="$PROJECT_NAME"
                          --build-arg VERSION="$VERSION" --build-arg COMMIT_ID="$COMMIT_ID"
                          --build-arg BUILD_DATE="$BUILD_DATE" --build-arg BUILD_EPOCH="$BUILD_EPOCH")
                        for tag in "${TAGS[@]}"; do args+=(--tag "$tag"); done
                        docker buildx build "${args[@]}" .
                        if [ -n "${DOCKER_USERNAME:-}" ]; then
                          registry="${DOCKER_REGISTRY:-docker.io}"
                          namespace="${DOCKER_ORG:-$DOCKER_USERNAME}"
                          third_party="$registry/$namespace/$PROJECT_NAME"
                          printf '%s' "$DOCKER_TOKEN" | docker login "$registry" --username "$DOCKER_USERNAME" --password-stdin
                          for tag in "${TAGS[@]}"; do docker buildx imagetools create --tag "$third_party:${tag##*:}" "$tag"; done
                        fi
                        if [ "${BRANCH_NAME:-}" = main ] && [ -f docker/Dockerfile.dev ]; then
                          docker buildx build --platform "linux/amd64,linux/arm64" --push --file docker/Dockerfile.dev \\
                            --annotation "manifest:org.opencontainers.image.licenses=$DISTRIBUTION_LICENSE" \\
                            --build-arg PROJECT_ORG="$PROJECT_ORG" --build-arg PROJECT_NAME="$PROJECT_NAME" \\
                            --build-arg COMMIT_ID="$COMMIT_ID" --build-arg BUILD_DATE="$BUILD_DATE" \\
                            --build-arg BUILD_EPOCH="$BUILD_EPOCH" --tag "$IMAGE:devel" .
                          if [ -n "${DOCKER_USERNAME:-}" ]; then
                            docker buildx imagetools create --tag "$third_party:devel" "$IMAGE:devel"
                          fi
                        fi
                            '''
                        }
                        if (env.DOCKER_USERNAME?.trim()) {
                            withCredentials([string(credentialsId: 'DOCKER_TOKEN', variable: 'DOCKER_TOKEN')]) {
                                publish()
                            }
                        } else {
                            publish()
                        }
                    }
                }
            }
        }
        stage('Release') {
            when { tag pattern: '^[vV]?[0-9]+[.][0-9]+[.][0-9]+$', comparator: 'REGEXP' }
            steps {
                script {
                    withCredentials([string(credentialsId: env.JENKINS_RELEASE_CREDENTIAL_ID, variable: 'RELEASE_TOKEN')]) {
                        sh '''mkdir -p binaries
                PROJECT_NAME="$(git remote get-url origin | awk -F '[:/]' '{ name = $NF; sub(/[.]git$/, "", name); print name }')"
                BUILD_EPOCH="$(date -u +%s)"
                COMMIT_ID="$(git rev-parse --short=7 HEAD)"
                VERSION="${TAG_NAME#[vV]}"
                RUST_TOOLCHAIN="$(awk -F '"' '/^channel = / { print $2; exit }' rust-toolchain.toml)"
                export CC_aarch64_pc_windows_gnullvm="$PWD/packaging/toolchains/zig-clang.sh"
                export CFLAGS_aarch64_pc_windows_gnullvm="-target aarch64-windows-gnu -fno-sanitize=undefined"
                for TARGET in x86_64-unknown-linux-musl aarch64-unknown-linux-musl x86_64-unknown-freebsd aarch64-unknown-freebsd x86_64-unknown-netbsd x86_64-pc-windows-gnu aarch64-pc-windows-gnullvm x86_64-apple-darwin aarch64-apple-darwin; do
                  case "$TARGET" in
                    *-unknown-freebsd|*-unknown-netbsd) "$PWD/scripts/docker-run.sh" --rm --name "$PROJECT_NAME-$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \\n' | cut -c1-8)" -e VERSION="$VERSION" -e COMMIT_ID="$COMMIT_ID" -e BUILD_EPOCH="$BUILD_EPOCH" -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" bash scripts/build-bsd-release.sh "$TARGET" "$VERSION" "$COMMIT_ID" "$BUILD_EPOCH" ;;
                    *-unknown-linux-musl|*-pc-windows-*) "$PWD/scripts/docker-run.sh" --rm --name "$PROJECT_NAME-$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \\n' | cut -c1-8)" -e VERSION="$VERSION" -e COMMIT_ID="$COMMIT_ID" -e BUILD_EPOCH="$BUILD_EPOCH" -e CC_aarch64_pc_windows_gnullvm=/work/packaging/toolchains/zig-clang.sh -e "CFLAGS_aarch64_pc_windows_gnullvm=-target aarch64-windows-gnu -fno-sanitize=undefined" -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" cargo --config .cargo/release-paths.toml zigbuild --release --target "$TARGET" ;;
                    *) "$PWD/scripts/docker-run.sh" --rm --name "$PROJECT_NAME-$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \\n' | cut -c1-8)" -e VERSION="$VERSION" -e COMMIT_ID="$COMMIT_ID" -e BUILD_EPOCH="$BUILD_EPOCH" -e CC_aarch64_pc_windows_gnullvm=/work/packaging/toolchains/zig-clang.sh -e "CFLAGS_aarch64_pc_windows_gnullvm=-target aarch64-windows-gnu -fno-sanitize=undefined" -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" cargo --config .cargo/release-paths.toml zigbuild --release --target "$TARGET" ;;
                  esac
                  case "$TARGET" in
                    x86_64-unknown-freebsd) ARTIFACT="$PROJECT_NAME-freebsd-amd64"; BIN=pkmgr ;;
                    aarch64-unknown-freebsd) ARTIFACT="$PROJECT_NAME-freebsd-arm64"; BIN=pkmgr ;;
                    x86_64-unknown-netbsd) ARTIFACT="$PROJECT_NAME-netbsd-amd64"; BIN=pkmgr ;;
                    x86_64-unknown-linux-musl) ARTIFACT="$PROJECT_NAME-linux-amd64"; BIN=pkmgr ;;
                    aarch64-unknown-linux-musl) ARTIFACT="$PROJECT_NAME-linux-arm64"; BIN=pkmgr ;;
                    x86_64-pc-windows-gnu) ARTIFACT="$PROJECT_NAME-windows-amd64.exe"; BIN=pkmgr.exe ;;
                    aarch64-pc-windows-gnullvm) ARTIFACT="$PROJECT_NAME-windows-arm64.exe"; BIN=pkmgr.exe ;;
                    x86_64-apple-darwin) ARTIFACT="$PROJECT_NAME-darwin-amd64"; BIN=pkmgr ;;
                    aarch64-apple-darwin) ARTIFACT="$PROJECT_NAME-darwin-arm64"; BIN=pkmgr ;;
                  esac
                  cp "$CARGO_TARGET_DIR/$TARGET/release/$BIN" "binaries/$ARTIFACT"
                  case "$TARGET" in
                    *-unknown-linux-musl) LINKAGE="$("$PWD/scripts/docker-run.sh" --rm -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" ldd "$CARGO_TARGET_DIR/$TARGET/release/$BIN" 2>&1 || true)"; printf '%s\n' "$LINKAGE"; printf '%s\n' "$LINKAGE" | grep -qiE 'not a dynamic executable|statically linked|not a valid dynamic program' ;;
                    *-unknown-freebsd|*-unknown-netbsd) "$PWD/scripts/docker-run.sh" --rm --name "$PROJECT_NAME-$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \\n' | cut -c1-8)" -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" bash scripts/check-bsd-linkage.sh "$TARGET" "$CARGO_TARGET_DIR/$TARGET/release/$BIN" ;;
                    *-apple-darwin) LINKAGE="$("$PWD/scripts/docker-run.sh" --rm -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" llvm23-otool -L "$CARGO_TARGET_DIR/$TARGET/release/$BIN")"; printf '%s\n' "$LINKAGE"; if printf '%s\n' "$LINKAGE" | sed -n '2,$p' | grep -Ev '^[[:space:]]*(/usr/lib/|/System/Library/(Frameworks|PrivateFrameworks)/|@rpath/libSystem[.]B[.]dylib|libSystem[.]B[.]dylib([[:space:]]|$))'; then echo 'ERROR: Unexpected non-Apple dynamic library dependency'; exit 1; fi ;;
                    *-pc-windows-*) "$PWD/scripts/docker-run.sh" --rm --name "$PROJECT_NAME-$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \\n' | cut -c1-8)" -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" bash scripts/check-windows-linkage.sh "$CARGO_TARGET_DIR/$TARGET/release/$BIN" ;;
                  esac
                done
                cp Cargo.toml Cargo.lock binaries/
                "$PWD/scripts/docker-run.sh" --rm --name "$PROJECT_NAME-$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \\n' | cut -c1-8)" -e BUILD_EPOCH="$BUILD_EPOCH" -v "$PWD:/work" -w /work/binaries "$TOOLCHAIN_IMAGE" cargo cyclonedx --manifest-path Cargo.toml --format json --override-filename bom
                mv -- binaries/bom.cdx.json "binaries/$PROJECT_NAME-bom.json"
                rm -- binaries/Cargo.toml binaries/Cargo.lock
                DISTRIBUTION_LICENSE="$(sed -n 's/^distribution_license:[[:space:]]*//p' IDEA.md | head -n 1)"
                if [ -z "$DISTRIBUTION_LICENSE" ]; then DISTRIBUTION_LICENSE=GPL-3.0-or-later; fi
                printf 'Distribution license: %s\n\n' "$DISTRIBUTION_LICENSE" > binaries/release-notes.txt
                git log -n 50 --format='%h %s' >> binaries/release-notes.txt
                project_tmp_root="${TMPDIR:-$HOME/.local/tmp}/pkmgr/pkmgr"
                mkdir -p "$project_tmp_root/runs"
                release_files="$(mktemp "$project_tmp_root/runs/release-files.XXXXXX")"
                trap 'rm -- "$release_files"' EXIT
                cd binaries
                find . -maxdepth 1 -type f ! -name sha256.txt ! -name sha512.txt -printf '%f\n' | sort > "$release_files"
                while IFS= read -r file; do sha256sum "$file"; done < "$release_files" > sha256.txt
                while IFS= read -r file; do sha512sum "$file"; done < "$release_files" > sha512.txt
                if grep -nE -- '\\$\\{|\\$\\{\\{|\\{(project_name|project_org|version)\\}' release-notes.txt; then echo 'ERROR: unexpanded release placeholder'; exit 1; fi
                '''
                        sh '''set -euo pipefail
                        REMOTE_URL="$(git remote get-url origin)"
                        case "$REMOTE_URL" in
                          https://github.com/*) REPOSITORY_PATH="${REMOTE_URL#https://github.com/}" ;;
                          ssh://git@github.com/*) REPOSITORY_PATH="${REMOTE_URL#ssh://git@github.com/}" ;;
                          git@github.com:*) REPOSITORY_PATH="${REMOTE_URL#git@github.com:}" ;;
                          *) echo 'ERROR: Jenkins release API supports the GitHub origin only'; exit 1 ;;
                        esac
                        REPOSITORY_PATH="${REPOSITORY_PATH%.git}"
                        case "$REPOSITORY_PATH" in */*) ;; *) echo 'ERROR: GitHub origin must include owner and repository'; exit 1 ;; esac
                        "$PWD/scripts/docker-run.sh" --rm \\
                          -e RELEASE_TOKEN -e TAG_NAME="$TAG_NAME" \\
                          -e GITHUB_REPOSITORY="$REPOSITORY_PATH" \\
                          -i -v "$PWD:/work" -w /work "$TOOLCHAIN_IMAGE" sh -s <<'API_SCRIPT'
                        set -eu
                        API_URL="https://api.github.com/repos/$GITHUB_REPOSITORY"
                        response="$(curl --silent --show-error --write-out '\n%{http_code}' \\
                          --header "Authorization: Bearer $RELEASE_TOKEN" \\
                          --header 'Accept: application/vnd.github+json' \\
                          "$API_URL/releases/tags/$TAG_NAME")"
                        status="$(printf '%s\n' "$response" | tail -n 1)"
                        release_json="$(printf '%s\n' "$response" | sed '$d')"
                        if [ "$status" = 404 ]; then
                          release_json="$(jq -n --arg tag "$TAG_NAME" --rawfile body binaries/release-notes.txt \\
                            '{tag_name: $tag, name: $tag, body: $body, draft: false, prerelease: false}' | \\
                            curl --fail --silent --show-error --request POST \\
                              --header "Authorization: Bearer $RELEASE_TOKEN" \\
                              --header 'Accept: application/vnd.github+json' \\
                              --header 'Content-Type: application/json' --data-binary @- \\
                              "$API_URL/releases")"
                        elif [ "$status" != 200 ]; then
                          echo "ERROR: GitHub release lookup failed with HTTP $status"
                          exit 1
                        fi
                        release_id="$(printf '%s' "$release_json" | jq -er '.id')"
                        for file in binaries/*; do
                          asset="${file##*/}"
                          assets="$(curl --fail --silent --show-error \\
                            --header "Authorization: Bearer $RELEASE_TOKEN" \\
                            --header 'Accept: application/vnd.github+json' \\
                            "$API_URL/releases/$release_id/assets")"
                          asset_ids="$(printf '%s' "$assets" | jq -r --arg name "$asset" '.[] | select(.name == $name) | .id')"
                          for asset_id in $asset_ids; do
                            curl --fail --silent --show-error --request DELETE \
                              --header "Authorization: Bearer $RELEASE_TOKEN" \
                              --header 'Accept: application/vnd.github+json' \
                              "$API_URL/releases/$release_id/assets/$asset_id" >/dev/null
                          done
                          curl --fail --silent --show-error --request POST \\
                            --header "Authorization: Bearer $RELEASE_TOKEN" \\
                            --header 'Accept: application/vnd.github+json' \\
                            --header 'Content-Type: application/octet-stream' \\
                            --data-binary "@$file" \\
                            "https://uploads.github.com/repos/$GITHUB_REPOSITORY/releases/$release_id/assets?name=$asset" >/dev/null
                        done
                        API_SCRIPT
                        '''
                    }
                }
                archiveArtifacts artifacts: 'binaries/*', fingerprint: true
                currentBuild.description = "Release ${env.TAG_NAME} artifacts and notes"
            }
        }
    }
    post {
        always {
            cleanWs(deleteDirs: true, notFailBuild: true)
        }
    }
}
