# AI Implementation Backlog

- Finish the exhaustive AI.md PART 0–14 requirement-to-code trace and implement any remaining code gaps. Keep unresolved AI.md cross-reference and exit-code contradictions documented without changing AI.md.
- Verify tag-based release publishing on the configured provider, including the complete release artifact set, SBOM, aggregate checksum manifests, attestations, and provenance. The GitHub release matrix workflow passed on 2026-12-16 (run `49839842198`), building both Darwin targets on an SDK-capable runner, passing `lipo` architecture checks and `otool` Apple-library checks, and uploading both artifacts. Push CI passed (run `49839829151`).
- Finish the AI.md output-layer audit for progress reporting and every user-facing size, duration, count, and timestamp. Counts identified in command summaries, ISO/cache output, doctor diagnostics, recovery, and symlink output now use the shared formatter; preserve numeric values in machine-readable output and logs.
- Finish the AI.md app-owned progress and diagnostic audit for long-running subprocess paths, then verify the final CLI output against the spec.
