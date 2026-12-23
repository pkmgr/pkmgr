#!/usr/bin/env bash
set -euo pipefail

if [[ "${INCUS_TESTS:-}" != "1" ]]; then
  printf 'Set INCUS_TESTS=1 to run the optional Incus distribution checks.\n' >&2
  exit 64
fi

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
make -C "$project_root" release TARGETS=x86_64-unknown-linux-musl
project_org="$(git -C "$project_root" remote get-url origin | sed -E 's#^https?://[^/]+/([^/]+)/.*#\1#;t;s#^git@[^:]+:([^/]+)/.*#\1#')"
internal_name="$(sed -n 's/^internal_name:[[:space:]]*//p' "$project_root/IDEA.md" | head -n 1)"
release_dir="${PROJECT_TMP_DIR:-${TMPDIR:-$HOME/.local/tmp}/$project_org/$internal_name}/rust/release"
exec make -C "$project_root" test PKMGR_INCUS_TESTS=1 PKMGR_INCUS_BINARY="$release_dir/pkmgr-linux-amd64"
