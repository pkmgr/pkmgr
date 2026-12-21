# Unfinished Work

- Resolve whether the Python and Ruby source installers fall under IDEA.md's
  prohibition on executing downloaded shell scripts in package, binary, or
  repository workflows. If they do, preserve language-runtime installation
  without executing the downloaded `configure` scripts. The user decision is
  pending.
- Resolve the contradictory static-link placement instructions in AI.md Part
  5. Lines 865 and 920 prohibit static rustflags in `.cargo/config.toml`, while
  lines 889, 904–918, and 2671 require them there.
- Correct or identify the intended destinations for the AI.md Part 5
  cross-references to Parts 23 and 24 (around line 1002); the document defines
  only Parts 0–14.
- Dispatch the updated GitHub release workflow on `main` after push and verify
  every build job, including macOS and FreeBSD. The release job must remain
  skipped because `main` is not a release tag. A prior non-publishing run
  stalled in macOS for over two hours without logs and was canceled.
- Complete Pass 6's exhaustive exported-symbol and input-validation-branch
  trace in AUDIT.AI.md.
- Verify published SBOM, aggregate checksums, and provenance attestations only
  when an authorized version-tagged release is requested.
