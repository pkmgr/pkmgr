# Unfinished Work

- Resolve AI.md Part 5's static-link rustflags placement contradiction with
  the spec owner. Lines 904–918 require static-link rustflags in
  `.cargo/config.toml`; line 920 explicitly prohibits them there and requires
  release-command `--config`. Preserve the tested dynamic host behavior for
  proc-macro builds while implementing the owner's resolution. Do not change
  AI.md from this project.
