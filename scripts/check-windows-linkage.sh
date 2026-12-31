#!/usr/bin/env bash
# shellcheck shell=bash
# - - - - - - - - - - - - - - - - - - - - - - - - -
##@Version           :  202612301700-git
# @@Author           :  Jason Hempstead
# @@Contact          :  git-admin@casjaysdev.pro
# @@License          :  WTFPL
# @@ReadME           :  README.md
# @@Copyright        :  Copyright: (c) 2026 Jason Hempstead, Casjays Developments
# @@Created          :  Wednesday, December 30, 2026 17:00 EST
# @@File             :  check-windows-linkage.sh
# @@Description      :  Reject non-system DLL dependencies in Windows releases.
# @@Changelog        :  Validate each imported DLL against the Windows system set.
# @@TODO             :  None
# @@Other            :  Allows API set forwarders and Windows OS system DLLs.
# @@Resource         :  AI.md PART 0 and PART 5
# @@Terminal App     :  no
# @@sudo/root        :  no
# @@Template         :  shell/bash
# - - - - - - - - - - - - - - - - - - - - - - - - -
# shellcheck disable=SC1001,SC1003,SC2001,SC2003,SC2016,SC2031,SC2090,SC2115,SC2120,SC2155,SC2199,SC2229,SC2317,SC2329
# - - - - - - - - - - - - - - - - - - - - - - - - -
export VERSION="202612301700-git"

set -eo pipefail

binary=${1:?binary is required}
llvm_objdump=${2:-llvm23-objdump}

if ! command -v "$llvm_objdump" >/dev/null 2>&1; then
  printf 'LLVM objdump is unavailable: %s\n' "$llvm_objdump" >&2
  exit 1
fi

dependencies=$("$llvm_objdump" -p "$binary" | sed -n 's/^[[:space:]]*DLL Name: //p' | tr '[:upper:]' '[:lower:]')
if [[ -z $dependencies ]]; then
  printf 'No Windows DLL imports found in %s\n' "$binary" >&2
  exit 1
fi

printf '%s\n' "$dependencies"
while IFS= read -r dependency; do
  case "$dependency" in
  api-ms-win-*.dll | ext-ms-win-*.dll | advapi32.dll | bcrypt.dll | bcryptprimitives.dll | combase.dll | crypt32.dll | gdi32.dll | kernel32.dll | kernelbase.dll | msvcrt.dll | ntdll.dll | ole32.dll | oleaut32.dll | rpcrt4.dll | secur32.dll | shell32.dll | user32.dll | userenv.dll | version.dll | winhttp.dll | winmm.dll | ws2_32.dll) ;;
  *)
    printf 'Unexpected non-Windows system DLL dependency: %s\n' "$dependency" >&2
    exit 1
    ;;
  esac
done <<< "$dependencies"
