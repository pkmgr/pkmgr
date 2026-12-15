#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  printf 'Usage: %s\n\nClean pkmgr build outputs through the project Makefile.\n' "${0##*/}"
  exit 0
fi

if [[ $# -ne 0 ]]; then
  printf 'Usage: %s [--help]\n' "${0##*/}" >&2
  exit 64
fi

exec make -C "$project_root" clean
