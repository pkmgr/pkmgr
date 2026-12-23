#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
project_name="$(sed -n 's/^name = "\([^"]*\)"/\1/p' "$project_root/Cargo.toml" | head -n 1)"
project_org="$(git -C "$project_root" remote get-url origin | sed -E 's#^https?://[^/]+/([^/]+)/.*#\1#;t;s#^git@[^:]+:([^/]+)/.*#\1#')"
internal_name="$(sed -n 's/^internal_name:[[:space:]]*//p' "$project_root/IDEA.md" | head -n 1)"
project_tmp_dir="${PROJECT_TMP_DIR:-${TMPDIR:-$HOME/.local/tmp}/$project_org/$internal_name}"
make -C "$project_root" build

exec "$project_root/scripts/docker-run.sh" \
  -v "$project_tmp_dir:$project_tmp_dir" \
  "${PROJECT_IMAGE:-casjaysdev/rust:latest}" \
  "$project_tmp_dir/rust/bin/$project_name" "$@"
