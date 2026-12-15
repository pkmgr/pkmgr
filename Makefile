PROJECT_NAME ?= $(shell sed -n 's/^name = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)
PROJECT_ORG ?= $(shell git remote get-url origin 2>/dev/null | sed -E 's#^https?://[^/]+/([^/]+)/.*#\1#;t;s#^git@[^:]+:([^/]+)/.*#\1#')
INTERNAL_NAME ?= $(shell sed -n 's/^internal_name:[[:space:]]*//p' IDEA.md | head -n 1)
INTERNAL_ORG ?= $(shell sed -n 's/^internal_org:[[:space:]]*//p' IDEA.md | head -n 1)

VERSION ?= $(shell if [ -n "$${VERSION:-}" ]; then printf '%s' "$$VERSION"; elif [ -s release.txt ]; then tr -d '[:space:]' < release.txt; else git rev-parse --short=7 HEAD 2>/dev/null || printf 'devel'; fi)
COMMIT_ID := $(shell git rev-parse --short=7 HEAD 2>/dev/null || printf 'N/A')
BUILD_EPOCH := $(shell date -u +%s)
BUILD_DATE := $(shell date -u -d '@$(BUILD_EPOCH)' +%Y-%m-%dT%H:%M:%SZ)

TMP_ROOT ?= $(if $(TMPDIR),$(TMPDIR),$(HOME)/.local/tmp)
PROJECT_TMP_DIR ?= $(TMP_ROOT)/$(PROJECT_ORG)/$(INTERNAL_NAME)
CARGO_CACHE ?= $(PROJECT_TMP_DIR)/rust/cargo
RUSTUP_CACHE ?= $(PROJECT_TMP_DIR)/rust/rustup
SCCACHE_CACHE ?= $(PROJECT_TMP_DIR)/rust/sccache
CARGO_TARGET ?= $(PROJECT_TMP_DIR)/rust/target
BINDIR ?= $(PROJECT_TMP_DIR)/rust/bin
RELDIR ?= $(PROJECT_TMP_DIR)/rust/release

TARGET ?= x86_64-unknown-linux-musl
TARGETS ?= x86_64-unknown-linux-musl aarch64-unknown-linux-musl x86_64-pc-windows-gnu aarch64-pc-windows-gnullvm x86_64-apple-darwin aarch64-apple-darwin
MACOS_SDKROOT ?= $(shell xcrun --sdk macosx --show-sdk-path 2>/dev/null)
MACOS_SDK_DOCKER_ARGS = $(if $(strip $(MACOS_SDKROOT)),-v "$(MACOS_SDKROOT)":/opt/MacOSX.sdk:ro -e SDKROOT=/opt/MacOSX.sdk)
DOCKER_MEM ?= 8g
DOCKER_CPUS ?= 2
DOCKER_CPU_SHARES ?= 256
DOCKER_TIMEOUT ?= 3600

REGISTRY ?= ghcr.io/$(shell printf '%s' '$(PROJECT_ORG)/$(INTERNAL_NAME)' | tr '[:upper:]' '[:lower:]')
PROJECT_IMAGE ?= casjaysdev/rust:latest

CARGO_DOCKER = timeout -k 30 $(DOCKER_TIMEOUT) docker run --rm --no-healthcheck \
	--name $(PROJECT_NAME)-$$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \n' | cut -c1-8) \
	--memory=$(DOCKER_MEM) --cpus=$(DOCKER_CPUS) --cpu-shares=$(DOCKER_CPU_SHARES) \
	$(MACOS_SDK_DOCKER_ARGS) \
	-v "$(PWD)":/app \
	-v "$(PROJECT_TMP_DIR)":"$(PROJECT_TMP_DIR)" \
	-v "$(CARGO_CACHE)/registry":/usr/local/share/cargo/registry \
	-v "$(CARGO_CACHE)/git":/usr/local/share/cargo/git \
	-v "$(RUSTUP_CACHE)":/usr/local/share/rustup \
	-v "$(SCCACHE_CACHE)":/root/.cache/sccache \
	-v "$(CARGO_TARGET)":/app/target \
	-w /app \
	-e CARGO_HOME=/usr/local/share/cargo \
	-e RUSTUP_HOME=/usr/local/share/rustup \
	-e RUSTUP_TOOLCHAIN=stable \
	-e CARGO_INCREMENTAL=0 \
	-e RUSTC_WRAPPER=sccache \
	-e CARGO_TARGET_DIR=/app/target \
	-e VERSION=$(VERSION) \
	-e COMMIT_ID=$(COMMIT_ID) \
	-e BUILD_EPOCH=$(BUILD_EPOCH) \
	$(PROJECT_IMAGE)

RUSTUP_SEED_DOCKER = docker run --rm --no-healthcheck \
	--name $(PROJECT_NAME)-$$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \n' | cut -c1-8) \
	-v "$(CARGO_CACHE)":/tmp/cargo-cache \
	-v "$(RUSTUP_CACHE)":/tmp/rustup-cache \
	-v "$(SCCACHE_CACHE)":/root/.cache/sccache \
	$(PROJECT_IMAGE)

.DEFAULT_GOAL := help
.PHONY: build test release docker dev clean help prepare-caches

prepare-caches:
	@mkdir -p "$(CARGO_CACHE)" "$(RUSTUP_CACHE)" "$(SCCACHE_CACHE)" "$(CARGO_TARGET)"
	@if [ ! -d "$(RUSTUP_CACHE)/toolchains" ] || [ -z "$$(find "$(RUSTUP_CACHE)/toolchains" -mindepth 1 -maxdepth 1 -type d -print -quit)" ]; then \
	  $(RUSTUP_SEED_DOCKER) sh -c 'cp -a /usr/local/share/rustup/. /tmp/rustup-cache/'; \
	fi

build: prepare-caches
	@mkdir -p "$(BINDIR)"
	$(CARGO_DOCKER) cargo build --target "$(TARGET)"
	@cp "$(CARGO_TARGET)/$(TARGET)/debug/$(PROJECT_NAME)" "$(BINDIR)/$(PROJECT_NAME)"

dev: prepare-caches
	$(CARGO_DOCKER) cargo run -- $(ARGS)

test: prepare-caches
	@mkdir -p "$(PROJECT_TMP_DIR)/runs"
	$(CARGO_DOCKER) sh -c 'set -eu; \
	run_dir=$$(mktemp -d "$(PROJECT_TMP_DIR)/runs/run-XXXXXX"); \
	trap '\''rm -r -- "$$run_dir"'\'' EXIT INT TERM; \
	cargo fmt --all --check; \
	cargo clippy --workspace --all-targets --all-features -- -D warnings; \
	cargo audit; \
	cargo deny check licenses advisories bans sources; \
	cargo about generate --locked about.hbs --output-file "$$run_dir/licenses.generated.md"; \
	cr=$$(printf "\\r"); \
	sed "s/$${cr}$$//" "$$run_dir/licenses.generated.md" > "$$run_dir/licenses.normalized.md"; \
	mv "$$run_dir/licenses.normalized.md" "$$run_dir/licenses.generated.md"; \
	sed -n "/^## Apache License 2.0$$/,/END GENERATED/p" LICENSE.md | head -n -1 > "$$run_dir/licenses.committed.md"; \
	echo >> "$$run_dir/licenses.committed.md"; \
	diff -u "$$run_dir/licenses.generated.md" "$$run_dir/licenses.committed.md"; \
	cargo test --workspace --all-features; \
	cargo tarpaulin --workspace --all-features --engine Llvm --out Xml --output-dir "$$run_dir" --fail-under 60; \
	cargo doc --workspace --no-deps; \
	cargo run -- --version; \
	cargo run -- --help; \
	cargo run -- --licenses > "$$run_dir/licenses.smoke.md"; \
	test -s "$$run_dir/licenses.smoke.md"'

release: prepare-caches
	@mkdir -p "$(RELDIR)"
	$(CARGO_DOCKER) sh -c 'set -eu; \
	case " $(TARGETS) " in *-apple-darwin*) if [ ! -d "$${SDKROOT:-}" ]; then echo "macOS release targets need an Apple SDK; set MACOS_SDKROOT to a mounted MacOSX.sdk directory" >&2; exit 1; fi ;; esac; \
	export CC_aarch64_pc_windows_gnullvm="/app/packaging/toolchains/zig-clang.sh"; \
	export CFLAGS_aarch64_pc_windows_gnullvm="-target aarch64-windows-gnu"; \
	for target in $(TARGETS); do \
	  case "$$target" in \
	    *-unknown-linux-musl|*-pc-windows-gnu) \
	      cargo --config .cargo/release-paths.toml --config "target.$$target.rustflags=[\"-C\",\"target-feature=+crt-static\"]" zigbuild --release --target "$$target" ;; \
	    aarch64-pc-windows-gnullvm) \
	      cargo --config .cargo/release-paths.toml --config "target.$$target.rustflags=[\"-C\",\"target-feature=+crt-static\"]" zigbuild --release --target "$$target" ;; \
	    *) cargo --config .cargo/release-paths.toml zigbuild --release --target "$$target" ;; \
	  esac; \
	  case "$$target" in \
	    x86_64-unknown-linux-musl) artifact="$(PROJECT_NAME)-linux-amd64" ;; \
	    aarch64-unknown-linux-musl) artifact="$(PROJECT_NAME)-linux-arm64" ;; \
	    x86_64-pc-windows-gnu) artifact="$(PROJECT_NAME)-windows-amd64.exe" ;; \
	    aarch64-pc-windows-gnullvm) artifact="$(PROJECT_NAME)-windows-arm64.exe" ;; \
	    x86_64-apple-darwin) artifact="$(PROJECT_NAME)-darwin-amd64" ;; \
	    aarch64-apple-darwin) artifact="$(PROJECT_NAME)-darwin-arm64" ;; \
	    *) echo "Unsupported release target: $$target" >&2; exit 1 ;; \
	  esac; \
	  binary="$(PROJECT_NAME)"; \
	  case "$$target" in *-pc-windows-*) binary="$(PROJECT_NAME).exe" ;; esac; \
	  cp "target/$$target/release/$$binary" "$(RELDIR)/$$artifact"; \
	  strip "$(RELDIR)/$$artifact" 2>/dev/null || true; \
	done; \
	cp /app/Cargo.toml /app/Cargo.lock "$(RELDIR)/"; \
	cd "$(RELDIR)"; \
	cargo cyclonedx --manifest-path Cargo.toml --format json; \
	mv -- pkmgr.cdx.json "$(PROJECT_NAME)-bom.json"; \
	rm -- Cargo.toml Cargo.lock; \
	release_file_list=$$(mktemp "$(PROJECT_TMP_DIR)/runs/release-files-XXXXXX"); \
	trap '\''rm -- "$$release_file_list"'\'' EXIT INT TERM; \
	find . -maxdepth 1 -type f ! -name sha256.txt ! -name sha512.txt -printf "%f\\0" | sort -z > "$$release_file_list"; \
	xargs -0 -r sha256sum < "$$release_file_list" > sha256.txt; \
	xargs -0 -r sha512sum < "$$release_file_list" > sha512.txt'

docker:
	docker buildx build --platform linux/amd64 --load \
		--build-arg PROJECT_ORG="$(PROJECT_ORG)" \
		--build-arg PROJECT_NAME="$(PROJECT_NAME)" \
		--build-arg VERSION="$(VERSION)" \
		--build-arg COMMIT_ID="$(COMMIT_ID)" \
		--build-arg BUILD_EPOCH="$(BUILD_EPOCH)" \
		--build-arg BUILD_DATE="$(BUILD_DATE)" \
		--tag "$(REGISTRY):local" \
		--file docker/Dockerfile .

clean:
	@if [ -d "$(BINDIR)" ]; then rm -r -- "$(BINDIR)"; fi
	@if [ -d "$(RELDIR)" ]; then rm -r -- "$(RELDIR)"; fi

help:
	@printf '%s\n' \
		'build    Build the debug binary in Docker' \
		'test     Run formatting, lint, security, license, test, coverage, docs, and CLI gates in Docker' \
		'release  Build release artifacts and checksums in Docker' \
		'docker   Build the local multi-platform runtime image' \
		'dev      Run the application in the Rust toolchain container' \
		'clean    Remove generated project binaries and release artifacts' \
		'help     Show available targets'
