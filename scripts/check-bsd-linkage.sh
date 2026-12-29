#!/usr/bin/env bash

set -euo pipefail

target=${1:?target is required}
binary=${2:?binary is required}
llvm_objdump="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin/llvm-objdump"
test -x "$llvm_objdump"
bsd_headers=$("$llvm_objdump" -p "$binary" | grep -E -- '^[[:space:]]*(NEEDED|INTERP)([[:space:]]|$)' || true)
if grep -qE -- '^[[:space:]]*INTERP([[:space:]]|$)' <<<"$bsd_headers"; then
  printf 'Unexpected ELF interpreter in BSD binary:\n%s\n' "$bsd_headers" >&2
  exit 1
fi
if [[ $target == x86_64-unknown-netbsd ]]; then
  unexpected=
  while read -r header library; do
    [[ $header == NEEDED ]] || continue
    case "$library" in
    libc.so.12 | libgcc_s.so.1 | libm.so.0 | libpthread.so.1) ;;
    *) unexpected+=" $library" ;;
    esac
  done <<<"$bsd_headers"
  if [[ -n $unexpected ]]; then
    printf 'Unexpected non-system NetBSD runtime libraries:%s\n' "$unexpected" >&2
    exit 1
  fi
elif [[ -n $bsd_headers ]]; then
  printf 'Unexpected dynamic ELF metadata in FreeBSD binary:\n%s\n' "$bsd_headers" >&2
  exit 1
fi
