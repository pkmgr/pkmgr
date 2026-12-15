#!/usr/bin/env bash
set -euo pipefail

if [[ "${INCUS_TESTS:-}" != "1" ]]; then
  printf 'Set INCUS_TESTS=1 to run the optional Incus distribution checks.\n' >&2
  exit 64
fi

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
exec make -C "$project_root" test-incus
