#!/usr/bin/env bash
set -euo pipefail

__is_true() {
  local value="${1:-}"
  value="${value,,}"
  value="${value#"${value%%[![:space:]]*}"}"
  value="${value%"${value##*[![:space:]]}"}"
  case "$value" in
    1 | y | t | yes | true | on | ok | okay | enable | enabled | yep | yup | yeah | ja | aye | si | oui | da | hai | affirmative | accept | allow | grant | agree | approve | confirm | permit | include | active | sure | totally | always) return 0 ;;
    *) return 1 ;;
  esac
}

__is_false() {
  local value="${1:-}"
  value="${value,,}"
  value="${value#"${value%%[![:space:]]*}"}"
  value="${value%"${value##*[![:space:]]}"}"
  case "$value" in
    0 | n | f | no | false | off | disable | disabled | nope | nah | nay | nee | nix | nein | non | niet | iie | lie | negative | reject | block | revoke | deny | disagree | decline | cancel | forbid | exclude | inactive | noway | never | none) return 0 ;;
    *) return 1 ;;
  esac
}

if [[ -z "${INCUS_TESTS:-}" ]] || __is_false "$INCUS_TESTS"; then
  printf 'Set INCUS_TESTS to a truthy value to run the optional Incus distribution checks.\n' >&2
  exit 64
fi
if ! __is_true "$INCUS_TESTS"; then
  printf 'INCUS_TESTS has an unrecognized boolean value.\n' >&2
  exit 64
fi

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
make -C "$project_root" release TARGETS=x86_64-unknown-linux-musl
project_org="$(git -C "$project_root" remote get-url origin | sed -E 's#^https?://[^/]+/([^/]+)/.*#\1#;t;s#^git@[^:]+:([^/]+)/.*#\1#')"
internal_name="$(sed -n 's/^internal_name:[[:space:]]*//p' "$project_root/IDEA.md" | head -n 1)"
release_dir="${PROJECT_TMP_DIR:-${TMPDIR:-$HOME/.local/tmp}/$project_org/$internal_name}/rust/release"
exec make -C "$project_root" test PKMGR_TEST_MODE=incus PKMGR_INCUS_BINARY="$release_dir/pkmgr-linux-amd64"
