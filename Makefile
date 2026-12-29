PROJECT_NAME ?= $(shell sed -n 's/^name = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)
PROJECT_ORG ?= $(shell git remote get-url origin 2>/dev/null | sed -E 's#^https?://[^/]+/([^/]+)/.*#\1#;t;s#^git@[^:]+:([^/]+)/.*#\1#')
PROJECT_REPOSITORY ?= $(shell git remote get-url origin 2>/dev/null)
DISTRIBUTION_LICENSE ?= $(shell value=$$(sed -n 's/^distribution_license:[[:space:]]*//p' IDEA.md | head -n 1); printf '%s' "$${value:-GPL-3.0-or-later}")
MAINTAINER_NAME ?= $(shell sed -n 's/^maintainer_name:[[:space:]]*//p' IDEA.md | head -n 1)
MAINTAINER_EMAIL ?= $(shell sed -n 's/^maintainer_email:[[:space:]]*//p' IDEA.md | head -n 1)
MAINTAINER_ANNOTATION = $(MAINTAINER_NAME)$(if $(strip $(MAINTAINER_EMAIL)), <$(MAINTAINER_EMAIL)>)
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
TARGETS ?= x86_64-unknown-linux-musl aarch64-unknown-linux-musl x86_64-unknown-freebsd aarch64-unknown-freebsd x86_64-unknown-netbsd x86_64-pc-windows-gnu aarch64-pc-windows-gnullvm x86_64-apple-darwin aarch64-apple-darwin
MACOS_SDKROOT ?= $(shell xcrun --sdk macosx --show-sdk-path 2>/dev/null)
MACOS_SDK_DOCKER_ARGS = $(if $(strip $(MACOS_SDKROOT)),-v "$(MACOS_SDKROOT)":/opt/MacOSX.sdk:ro -e SDKROOT=/opt/MacOSX.sdk)
DOCKER_MEM ?= 8g
DOCKER_CPUS ?= 2
DOCKER_CPU_SHARES ?= 256
DOCKER_TIMEOUT ?= 3600
PKMGR_TEST_MODE ?= standard
PKMGR_INCUS_BINARY ?=
INCUS_CLIENT ?= $(shell command -v incus 2>/dev/null)
INCUS_SOCKET ?= $(if $(XDG_RUNTIME_DIR),$(XDG_RUNTIME_DIR)/incus/unix.socket,/var/lib/incus/unix.socket)

ifneq ($(words $(PKMGR_TEST_MODE)),1)
$(error PKMGR_TEST_MODE must be standard or incus)
endif
ifeq ($(filter $(PKMGR_TEST_MODE),standard incus),)
$(error PKMGR_TEST_MODE must be standard or incus)
endif

ifeq ($(PKMGR_TEST_MODE),incus)
ifeq ($(strip $(INCUS_CLIENT)),)
$(error PKMGR_TEST_MODE=incus requires the Incus client on the host)
endif
ifeq ($(wildcard $(INCUS_SOCKET)),)
$(error PKMGR_TEST_MODE=incus requires a running Incus daemon socket at $(INCUS_SOCKET))
endif
INCUS_DOCKER_ARGS = -v "$(INCUS_CLIENT):/usr/local/bin/incus:ro" -v "$(INCUS_SOCKET):$(INCUS_SOCKET)"
endif

REGISTRY ?= ghcr.io/$(shell printf '%s' '$(PROJECT_ORG)/$(INTERNAL_NAME)' | tr '[:upper:]' '[:lower:]')
PROJECT_IMAGE ?= casjaysdev/rust:latest
RUST_TOOLCHAIN ?= $(shell sed -n 's/^channel = "\([^"]*\)"/\1/p' rust-toolchain.toml)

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
	$(INCUS_DOCKER_ARGS) \
	-w /app \
	-e CARGO_HOME=/usr/local/share/cargo \
	-e RUSTUP_HOME=/usr/local/share/rustup \
	-e RUSTUP_TOOLCHAIN=$(RUST_TOOLCHAIN) \
	-e CARGO_INCREMENTAL=0 \
	-e RUSTC_WRAPPER=sccache \
	-e CARGO_TARGET_DIR=/app/target \
	-e PKMGR_INCUS_TESTS=$(if $(filter incus,$(PKMGR_TEST_MODE)),true,false) \
	-e PKMGR_INCUS_BINARY=$(PKMGR_INCUS_BINARY) \
	-e VERSION=$(VERSION) \
	-e COMMIT_ID=$(COMMIT_ID) \
	-e BUILD_EPOCH=$(BUILD_EPOCH) \
	$(PROJECT_IMAGE)

RUSTUP_SEED_DOCKER = timeout -k 30 $(DOCKER_TIMEOUT) docker run --rm --no-healthcheck \
	--name $(PROJECT_NAME)-$$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \n' | cut -c1-8) \
	--memory=$(DOCKER_MEM) --cpus=$(DOCKER_CPUS) --cpu-shares=$(DOCKER_CPU_SHARES) \
	-v "$(CARGO_CACHE)":/tmp/cargo-cache \
	-v "$(RUSTUP_CACHE)":/tmp/rustup-cache \
	-v "$(SCCACHE_CACHE)":/root/.cache/sccache \
	$(PROJECT_IMAGE)

.DEFAULT_GOAL := help
define PREPARE_CACHES
	@mkdir -p "$(CARGO_CACHE)" "$(RUSTUP_CACHE)" "$(SCCACHE_CACHE)" "$(CARGO_TARGET)"
	@if [ ! -d "$(RUSTUP_CACHE)/toolchains" ] || [ -z "$$(find "$(RUSTUP_CACHE)/toolchains" -mindepth 1 -maxdepth 1 -type d -print -quit)" ]; then \
	  $(RUSTUP_SEED_DOCKER) sh -c 'cp -a /usr/local/share/rustup/. /tmp/rustup-cache/'; \
	fi
endef

.PHONY: build test release docker clean help

build:
	$(PREPARE_CACHES)
	@mkdir -p "$(BINDIR)"
	@case "$(TARGET)" in \
	  *-apple-darwin) $(CARGO_DOCKER) cargo zigbuild --target "$(TARGET)" ;; \
	  *) $(CARGO_DOCKER) cargo build --target "$(TARGET)" ;; \
	esac
	@binary="$(PROJECT_NAME)"; \
	case "$(TARGET)" in *-windows-*) binary="$$binary.exe" ;; esac; \
	cp "$(CARGO_TARGET)/$(TARGET)/debug/$$binary" "$(BINDIR)/$$binary"

test:
	$(PREPARE_CACHES)
	@mkdir -p "$(PROJECT_TMP_DIR)/runs"
	$(CARGO_DOCKER) sh -c 'set -eu; \
	run_dir=$$(mktemp -d "$(PROJECT_TMP_DIR)/runs/run-XXXXXX"); \
	trap '\''rm -r -- "$$run_dir"'\'' EXIT INT TERM; \
	cargo fmt --all --check; \
	cargo clippy --workspace --all-targets --all-features -- -D warnings; \
	cargo audit; \
	cargo deny check licenses advisories bans sources; \
	cargo about generate --locked --all-features about.hbs --output-file "$$run_dir/licenses.generated.md"; \
	cr=$$(printf "\\r"); \
	tr -d "$$cr" < "$$run_dir/licenses.generated.md" > "$$run_dir/licenses.normalized.md"; \
	mv "$$run_dir/licenses.normalized.md" "$$run_dir/licenses.generated.md"; \
	sed -n "/^<!-- Generated by cargo-about from Cargo.lock — do not edit by hand -->$$/,/^<!-- END GENERATED: third-party crate attributions -->$$/p" LICENSE.md | tr -d "$$cr" > "$$run_dir/licenses.committed.md"; \
	diff -u "$$run_dir/licenses.generated.md" "$$run_dir/licenses.committed.md"; \
	cargo test --workspace --all-features --no-fail-fast; \
	cargo tarpaulin --workspace --all-features --engine Llvm --out Xml --output-dir "$$run_dir" --fail-under 60; \
	cargo doc --workspace --no-deps; \
	cargo run -- --version; \
	cargo run -- --help; \
	cargo run -- --licenses > "$$run_dir/licenses.smoke.md"; \
	test -s "$$run_dir/licenses.smoke.md"'

release:
	$(PREPARE_CACHES)
	@mkdir -p "$(RELDIR)"
	$(CARGO_DOCKER) sh -c 'set -eu; \
	case " $(TARGETS) " in *-apple-darwin*) if [ ! -d "$${SDKROOT:-}" ]; then echo "macOS release targets need an Apple SDK; set MACOS_SDKROOT to a mounted MacOSX.sdk directory" >&2; exit 1; fi ;; esac; \
	case " $(TARGETS) " in *-unknown-freebsd*|*-unknown-netbsd*) rustup target add --toolchain "$(RUST_TOOLCHAIN)" x86_64-unknown-freebsd aarch64-unknown-freebsd x86_64-unknown-netbsd; rustup component add --toolchain "$(RUST_TOOLCHAIN)" llvm-tools-preview ;; esac; \
	freebsd_amd64_sysroot="$(PROJECT_TMP_DIR)/freebsd/amd64/14.5"; freebsd_arm64_sysroot="$(PROJECT_TMP_DIR)/freebsd/arm64/14.5"; netbsd_sysroot="$(PROJECT_TMP_DIR)/netbsd/amd64/10.2"; \
	case " $(TARGETS) " in *x86_64-unknown-freebsd*) mkdir -p "$$freebsd_amd64_sysroot"; archive="$$freebsd_amd64_sysroot/base.txz"; if [ ! -s "$$archive" ]; then curl -fL --retry 3 https://download.freebsd.org/releases/amd64/14.5-RELEASE/base.txz -o "$$archive"; fi; printf "%s  %s\\n" d16b68fe0e9e136ce67ab1084042c848bbffecd1eb295f206bd1c6785deb45a4 "$$archive" | sha256sum -c -; tar -xJf "$$archive" -C "$$freebsd_amd64_sysroot" ./lib ./usr/include ./usr/lib ./usr/libdata ;; esac; \
	case " $(TARGETS) " in *aarch64-unknown-freebsd*) mkdir -p "$$freebsd_arm64_sysroot"; archive="$$freebsd_arm64_sysroot/base.txz"; if [ ! -s "$$archive" ]; then curl -fL --retry 3 https://download.freebsd.org/releases/arm64/aarch64/14.5-RELEASE/base.txz -o "$$archive"; fi; printf "%s  %s\\n" 4b7a61ed4ddbd598b5048d5800898ba0d43dcba4cdb12ba58302e0202eaa26aa "$$archive" | sha256sum -c -; tar -xJf "$$archive" -C "$$freebsd_arm64_sysroot" ./lib ./usr/include ./usr/lib ./usr/libdata ;; esac; \
	case " $(TARGETS) " in *-unknown-netbsd*) mkdir -p "$$netbsd_sysroot"; archive="$$netbsd_sysroot/base.tar.xz"; comp_archive="$$netbsd_sysroot/comp.tar.xz"; if [ ! -s "$$archive" ]; then curl -fL --retry 3 https://cdn.netbsd.org/pub/NetBSD/NetBSD-10.2/amd64/binary/sets/base.tar.xz -o "$$archive"; fi; if [ ! -s "$$comp_archive" ]; then curl -fL --retry 3 https://cdn.netbsd.org/pub/NetBSD/NetBSD-10.2/amd64/binary/sets/comp.tar.xz -o "$$comp_archive"; fi; printf "%s  %s\\n" 03e0876550f050776349cf487f73f313c9bad634bec1bcbf22ef0b297d1af61db587a3f08693adad2936adfa3663c6510e7d12a46fb806652cf904eb33c490be "$$archive" | sha512sum -c -; printf "%s  %s\\n" 9163f96f57e98e8de219034a5c74f5e3502385a8168f4da667408f98921f8bf4e4919775ccd06e3ea33ed93149c62b01f724f2d81bcf7e057ac0d8bfc5a4d51b "$$comp_archive" | sha512sum -c -; tar -xJf "$$archive" -C "$$netbsd_sysroot" ./lib ./usr/lib; tar -xJf "$$comp_archive" -C "$$netbsd_sysroot" ;; esac; \
	export CC_aarch64_pc_windows_gnullvm="/app/packaging/toolchains/zig-clang.sh"; \
	export CFLAGS_aarch64_pc_windows_gnullvm="-target aarch64-windows-gnu"; \
	for target in $(TARGETS); do \
	  case "$$target" in \
	    *-unknown-linux-musl|*-pc-windows-gnu|aarch64-pc-windows-gnullvm) \
	      cargo --config .cargo/release-paths.toml zigbuild --release --target "$$target" ;; \
	    *-unknown-freebsd) \
	      case "$$target" in x86_64-*) arch=amd64; triple=x86_64; rust_target=x86_64 ;; aarch64-*) arch=arm64; triple=aarch64; rust_target=aarch64 ;; esac; sysroot="$(PROJECT_TMP_DIR)/freebsd/$$arch/14.5"; \
	      env "CC_$${rust_target}_unknown_freebsd=clang" "CFLAGS_$${rust_target}_unknown_freebsd=--target=$${triple}-unknown-freebsd14.5 --sysroot=$$sysroot" VERSION="$(VERSION)" COMMIT_ID="$(COMMIT_ID)" BUILD_EPOCH="$(BUILD_EPOCH)" cargo --config .cargo/release-paths.toml --config "target.$$target.linker=\"clang\"" --config "target.$$target.rustflags=[\"-C\",\"target-feature=+crt-static\",\"-C\",\"link-arg=--target=$${triple}-unknown-freebsd14.5\",\"-C\",\"link-arg=--sysroot=$$sysroot\",\"-C\",\"link-arg=-fuse-ld=lld\",\"-C\",\"link-arg=-static\"]" build --release --target "$$target" ;; \
	    x86_64-unknown-netbsd) \
	      CC_x86_64_unknown_netbsd=clang CFLAGS_x86_64_unknown_netbsd="--target=x86_64-unknown-netbsd --sysroot=$$netbsd_sysroot" VERSION="$(VERSION)" COMMIT_ID="$(COMMIT_ID)" BUILD_EPOCH="$(BUILD_EPOCH)" cargo --config .cargo/release-paths.toml --config "target.x86_64-unknown-netbsd.linker=\"clang\"" --config "target.x86_64-unknown-netbsd.rustflags=[\"-C\",\"target-feature=+crt-static\",\"-C\",\"link-arg=--target=x86_64-unknown-netbsd\",\"-C\",\"link-arg=--sysroot=$$netbsd_sysroot\",\"-C\",\"link-arg=-fuse-ld=lld\",\"-C\",\"link-arg=-static\"]" build --release --target "$$target" ;; \
	    *) cargo --config .cargo/release-paths.toml zigbuild --release --target "$$target" ;; \
	  esac; \
	  case "$$target" in \
	    x86_64-unknown-linux-musl) artifact="$(PROJECT_NAME)-linux-amd64" ;; \
	    aarch64-unknown-linux-musl) artifact="$(PROJECT_NAME)-linux-arm64" ;; \
	    x86_64-unknown-freebsd) artifact="$(PROJECT_NAME)-freebsd-amd64" ;; \
	    aarch64-unknown-freebsd) artifact="$(PROJECT_NAME)-freebsd-arm64" ;; \
	    x86_64-unknown-netbsd) artifact="$(PROJECT_NAME)-netbsd-amd64" ;; \
	    x86_64-pc-windows-gnu) artifact="$(PROJECT_NAME)-windows-amd64.exe" ;; \
	    aarch64-pc-windows-gnullvm) artifact="$(PROJECT_NAME)-windows-arm64.exe" ;; \
	    x86_64-apple-darwin) artifact="$(PROJECT_NAME)-darwin-amd64" ;; \
	    aarch64-apple-darwin) artifact="$(PROJECT_NAME)-darwin-arm64" ;; \
	    *) echo "Unsupported release target: $$target" >&2; exit 1 ;; \
	  esac; \
	  binary="$(PROJECT_NAME)"; \
	  case "$$target" in *-pc-windows-*) binary="$(PROJECT_NAME).exe" ;; esac; \
	  binary_path="target/$$target/release/$$binary"; \
	  case "$$target" in \
	    *-unknown-linux-musl) \
	      linkage=$$(ldd "$$binary_path" 2>&1) || true; printf '%s\n' "$$linkage"; \
	      printf '%s\n' "$$linkage" | grep -qiE "not a dynamic executable|statically linked|not a valid dynamic program" ;; \
	    *-unknown-freebsd|*-unknown-netbsd) \
	      bash scripts/check-bsd-linkage.sh "$$target" "$$binary_path" ;; \
	    *-apple-darwin) \
	      llvm_objdump="$$(rustc --print sysroot)/lib/rustlib/$$(rustc -vV | sed -n "s/^host: //p")/bin/llvm-objdump"; \
	      test -x "$$llvm_objdump"; linkage=$$("$$llvm_objdump" --macho --dylibs-used "$$binary_path"); \
	      printf '%s\n' "$$linkage"; \
	      if printf '%s\n' "$$linkage" | tail -n +2 | grep -Ev "^[[:space:]]*(/usr/lib/|/System/Library/(Frameworks|PrivateFrameworks)/|@rpath/libSystem\\.B\\.dylib|libSystem\\.B\\.dylib([[:space:]]|$$))"; then \
	        echo "Unexpected non-Apple dynamic library dependency: $$target" >&2; exit 1; fi ;; \
	    *-pc-windows-*) \
	      llvm_objdump="$$(rustc --print sysroot)/lib/rustlib/$$(rustc -vV | sed -n "s/^host: //p")/bin/llvm-objdump"; \
	      test -x "$$llvm_objdump"; dependencies=$$("$$llvm_objdump" --private-headers "$$binary_path" | sed -n "s/^[[:space:]]*DLL Name: //p" | tr "[:upper:]" "[:lower:]"); \
	      test -n "$$dependencies"; printf '%s\n' "$$dependencies"; \
	      if printf '%s\n' "$$dependencies" | grep -Ev "^(api-ms-win-[a-z0-9-]+|ext-ms-win-[a-z0-9-]+|advapi32|bcrypt|bcryptprimitives|combase|crypt32|gdi32|kernel32|kernelbase|msvcrt|ntdll|ole32|oleaut32|rpcrt4|secur32|shell32|user32|userenv|version|winhttp|winmm|ws2_32)\\.dll$$"; then \
	        echo "Unexpected non-Windows system DLL dependency: $$target" >&2; exit 1; fi ;; \
	  esac; \
	  cp "$$binary_path" "$(RELDIR)/$$artifact"; \
	  strip "$(RELDIR)/$$artifact" 2>/dev/null || true; \
	done; \
	cp /app/Cargo.toml /app/Cargo.lock "$(RELDIR)/"; \
	cd "$(RELDIR)"; \
	cargo cyclonedx --manifest-path Cargo.toml --format json; \
	mv -- "$(PROJECT_NAME).cdx.json" "$(PROJECT_NAME)-bom.json"; \
	rm -- Cargo.toml Cargo.lock; \
	release_file_list=$$(mktemp "$(PROJECT_TMP_DIR)/runs/release-files-XXXXXX"); \
	trap '\''rm -- "$$release_file_list"'\'' EXIT INT TERM; \
	find . -maxdepth 1 -type f ! -name sha256.txt ! -name sha512.txt -printf "%f\\0" | sort -z > "$$release_file_list"; \
	xargs -0 -r sha256sum < "$$release_file_list" > sha256.txt; \
	xargs -0 -r sha512sum < "$$release_file_list" > sha512.txt'

docker:
	docker buildx build --load \
		--annotation "manifest:maintainer=$(MAINTAINER_ANNOTATION)" \
		--annotation "manifest:org.opencontainers.image.vendor=$(PROJECT_ORG)" \
		--annotation "manifest:org.opencontainers.image.authors=$(PROJECT_ORG)" \
		--annotation "manifest:org.opencontainers.image.title=$(PROJECT_NAME)" \
		--annotation "manifest:org.opencontainers.image.base.name=$(PROJECT_NAME)" \
		--annotation "manifest:org.opencontainers.image.description=Containerized version of $(PROJECT_NAME)" \
		--annotation "manifest:org.opencontainers.image.url=$(PROJECT_REPOSITORY)" \
		--annotation "manifest:org.opencontainers.image.source=$(PROJECT_REPOSITORY)" \
		--annotation "manifest:org.opencontainers.image.documentation=$(PROJECT_REPOSITORY)" \
		--annotation "manifest:org.opencontainers.image.vcs-type=Git" \
		--annotation "manifest:com.github.containers.toolbox=false" \
		--annotation "manifest:org.opencontainers.image.licenses=$(DISTRIBUTION_LICENSE)" \
		--annotation "manifest:org.opencontainers.image.created=$(BUILD_DATE)" \
		--annotation "manifest:org.opencontainers.image.version=$(VERSION)" \
		--annotation "manifest:org.opencontainers.image.schema-version=$(VERSION)" \
		--annotation "manifest:org.opencontainers.image.revision=$(COMMIT_ID)" \
		--build-arg PROJECT_ORG="$(PROJECT_ORG)" \
		--build-arg PROJECT_NAME="$(PROJECT_NAME)" \
		--build-arg VERSION="$(VERSION)" \
		--build-arg COMMIT_ID="$(COMMIT_ID)" \
		--build-arg BUILD_EPOCH="$(BUILD_EPOCH)" \
		--build-arg BUILD_DATE="$(BUILD_DATE)" \
		--tag "$(REGISTRY):$(VERSION)" \
		--tag "$(REGISTRY):latest" \
		--file docker/Dockerfile .

clean:
	@if [ -d "$(BINDIR)" ]; then rm -r -- "$(BINDIR)"; fi
	@if [ -d "$(RELDIR)" ]; then rm -r -- "$(RELDIR)"; fi

help:
	@printf '%s\n' \
		'build    Build the debug binary in Docker' \
		'test     Run formatting, lint, security, license, test, coverage, docs, and CLI gates in Docker' \
		'release  Build release artifacts and checksums in Docker' \
		'docker   Build and load a local-platform runtime image' \
		'clean    Remove generated project binaries and release artifacts' \
		'help     Show available targets'
