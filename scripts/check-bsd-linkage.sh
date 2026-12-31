#!/usr/bin/env bash
# shellcheck shell=bash
# - - - - - - - - - - - - - - - - - - - - - - - - -
##@Version           :  202612300743-git
# @@Author           :  Jason Hempstead
# @@Contact          :  git-admin@casjaysdev.pro
# @@License          :  WTFPL
# @@ReadME           :  README.md
# @@Copyright        :  Copyright: (c) 2026 Jason Hempstead, Casjays Developments
# @@Created          :  Wednesday, December 30, 2026 07:43 EST
# @@File             :  check-bsd-linkage.sh
# @@Description      :  Reject unexpected dynamic dependencies in BSD binaries.
# @@Changelog        :  Add metadata and keep the target linkage check current.
# @@TODO             :  None
# @@Other            :  Allows only verified NetBSD base-system sonames.
# @@Resource         :  AI.md PART 0 and PART 5
# @@Terminal App     :  no
# @@sudo/root        :  no
# @@Template         :  shell/bash
# - - - - - - - - - - - - - - - - - - - - - - - - -
# shellcheck disable=SC1001,SC1003,SC2001,SC2003,SC2016,SC2031,SC2090,SC2115,SC2120,SC2155,SC2199,SC2229,SC2317,SC2329
# - - - - - - - - - - - - - - - - - - - - - - - - -
export VERSION="202612300743-git"

set -eo pipefail

target=${1:?target is required}
binary=${2:?binary is required}
llvm_objdump=llvm23-objdump
if ! command -v "$llvm_objdump" >/dev/null 2>&1; then
  printf 'LLVM objdump is unavailable: %s\n' "$llvm_objdump" >&2
  exit 1
fi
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
