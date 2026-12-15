# AI Implementation Backlog

- Finish the exhaustive AI.md PART 0–14 requirement-to-code trace and implement any remaining code gaps. Keep unresolved AI.md cross-reference and exit-code contradictions documented without changing AI.md.
- Complete and verify the full release matrix on an SDK-capable macOS runner. Linux and Windows targets built locally; macOS linking requires a mounted Apple SDK. `make release` now accepts `MACOS_SDKROOT` and fails early when the SDK is unavailable.
- Update and execute release workflows on the configured provider with the Apple SDK available to the macOS targets. Verify the complete artifact set, static-linkage rules, SBOM, checksum manifests, attestations, and provider quality gates. The GitHub CI workflow passed all seven jobs on 2026-12-15 (run `49472932369`).
- Finish the AI.md output-layer audit for progress reporting and every user-facing size, duration, count, and timestamp. Counts identified in command summaries, ISO/cache output, doctor diagnostics, recovery, and symlink output now use the shared formatter; preserve numeric values in machine-readable output and logs.
- Finish the AI.md app-owned progress and diagnostic audit for long-running subprocess paths, then verify the final CLI output against the spec.
