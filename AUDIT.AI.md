# Project Audit

Started: 2026-12-13

## Pass 1: Security
- [x] `src/repos/gpg.rs`: repository GPG-key imports now use the safe HTTP client, and the pacman local-sign path checks failure and signs the imported fingerprint.
- [x] `src/profiles/manager.rs`: profile editing uses the shared profile-path validator and has a traversal regression test.
- [x] `src/commands/doctor.rs` and `src/doctors/report.rs`: `PKMGR_EXPORT_REPORT` is an explicit opt-in that writes a timestamped Markdown report in the current directory. The report includes hostname, OS/kernel, uptime, CPU/memory/disk totals, health findings, details, and recommendations; review it before sharing because host and diagnostic details can identify the system. Destination behavior and report contents are covered by the export implementation and tests.

## Pass 2: Code Quality
- [x] `src/cores/logging.rs`: log write failures were discarded — emit a concise stderr error without recursively logging.
- [x] `src/main.rs`: the panic hook exposed raw panic details in production — use sanitized diagnostics only in debug builds and a generic production message.
- [x] `src/usbs/wizard.rs`: the quit key called `process::exit(0)` — return through normal cleanup instead.

## Pass 3: Logic
- [x] `src/cores/ui_mode.rs` and `src/ui/output.rs`: `NO_COLOR=0` was treated as unset — treat every non-empty `NO_COLOR` value as disabling color, emoji, and color-dependent automatic TUI selection.
- [x] `src/usbs/device.rs`: external block counts were multiplied by 512 without overflow checking — skip devices whose byte size overflows.
- [x] PART 7 count display: package summaries, ISO/cache output, doctor diagnostics, recovery, and symlink output use the shared locale-aware count formatter. Structured and machine-readable values remain numeric.

## Pass 4: Documentation
- [x] `README.md`: runtime environment variables were undocumented — document the runtime variables read by the app and their effects.
- [ ] Recheck README usage examples against actual CLI behavior.

## Pass 5: Spec Compliance
- [x] AI.md directory naming: unlisted singular Rust source directories were renamed to plural names while preserving the public module names through explicit `#[path]` attributes. Exact paths listed in PART 5 remain as specified.
- [ ] AI.md Part 5 line 1002 references PART 23 and PART 24, but the document defines only PARTS 0–14; its installer-scope cross-reference cannot be resolved from AI.md.
- [x] Installers were moved to `packaging/installers/`; default scope is user-local, global scope is explicit and never escalates privileges, release downloads require HTTPS including redirects, and SHA-256 is verified before installation.
- [ ] AI.md Part 14 has conflicting `--config-test` invalid-config exit codes: §Signals & Lifecycle requires 78 (`EX_CONFIG`) at line 3172, while the Daemon Checklist says 1 at line 3222. No daemon/config-test implementation exists in the code; conditional applicability cannot be determined without the IDEA.md declaration, which this audit was instructed not to inspect.
- [x] PART 7: terminal color and emoji resolution is centralized in the output layer, including `NO_COLOR`, `TERM=dumb`, TTY capability, CLI force, and configured preferences; progress and the About TUI consume the resolved policy.
- [x] PART 7: `PKMGR_CONFIG__<SECTION>__<KEY>` applies typed overrides to existing config settings without persisting them; `PKMGR_UI_MODE` and `PKMGR_COLOR` remain supported aliases, and README documents precedence and value forms.
- [x] PART 12: required `.claude/memory/MEMORY.md` was missing — created the empty project memory index.
- [x] Updated AI.md release matrix: added `aarch64-pc-windows-gnullvm` to the pinned Rust target list, Makefile matrix, artifact mapping, and release provider workflows.
- [x] Updated AI.md completion matrix: integration coverage now exercises candidate generation through the real runtime adapter for bash, zsh, fish, PowerShell, and pwsh, including both argument orders and flag values.
- [x] Windows ARM64 cross-release: `aarch64-pc-windows-gnullvm` builds through a Zig-backed Clang wrapper, including the `ring` C build.
- [x] The full Docker quality gate and direct Clippy gate passed after count formatting and the macOS-only import fix.
- [ ] The full release matrix is incomplete locally: macOS linking requires an Apple SDK, unavailable in the Linux toolchain container. The Makefile accepts `MACOS_SDKROOT` and checks for the SDK before building; run the matrix on an SDK-capable runner.
- [x] GitHub CI run `49472932369` passed on 2026-12-15: lint, workflow-policy, vulnerability scan, secret scan, image scan, tests, and build.
- [ ] Release, SBOM, static-linkage, checksum, and attestation behavior still requires execution on the configured provider with an Apple SDK-capable runner. Do not treat workflow listings or local syntax checks as provider verification.

## Pass 6: Code Flow Trace
- [ ] Complete the exhaustive requirement-to-code map for every PART and the end-to-end CLI/config/environment/process/network/storage data-flow trace before reporting project-wide alignment.
