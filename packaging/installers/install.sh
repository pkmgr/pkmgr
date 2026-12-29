#!/usr/bin/env bash
# Install pkmgr from a published GitHub release.

set -euo pipefail

readonly BINARY_NAME="pkmgr"
readonly REPOSITORY="pkmgr/pkmgr"
readonly USER_INSTALL_DIR="${HOME:?HOME must be set}/.local/bin"
readonly GLOBAL_INSTALL_DIR="/usr/local/bin"
VERSION="latest"
GLOBAL_INSTALL=0

__usage() {
  cat <<'EOF'
Usage: install.sh [--user|--global] [--version VERSION]

Install pkmgr from a published release. User scope is the default.
--global requires an explicit request and sufficient existing permissions.
EOF
}

__fail() {
  printf 'Error: %s\n' "$1" >&2
  exit 1
}

while (($#)); do
  case "$1" in
    --user) GLOBAL_INSTALL=0; shift ;;
    --global) GLOBAL_INSTALL=1; shift ;;
    --version)
      (($# >= 2)) || __fail '--version requires a value'
      VERSION=$2
      shift 2
      ;;
    --help|-h) __usage; exit 0 ;;
    *) __fail "unknown option: $1" ;;
  esac
done

[[ "$VERSION" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]] || __fail 'invalid release version'

case "$(uname -s)" in
  Linux*) platform=linux ;;
  Darwin*) platform=darwin ;;
  FreeBSD*) platform=freebsd ;;
  NetBSD*) platform=netbsd ;;
  *) __fail "unsupported operating system: $(uname -s)" ;;
esac

case "$(uname -m)" in
  x86_64|amd64) arch=amd64 ;;
  aarch64|arm64) arch=arm64 ;;
  *) __fail "unsupported architecture: $(uname -m)" ;;
esac

if [[ "$platform" == netbsd && "$arch" != amd64 ]]; then
  __fail "unsupported release artifact: ${platform}-${arch}"
fi

if ((GLOBAL_INSTALL)); then
  install_dir=$GLOBAL_INSTALL_DIR
  if ((EUID != 0)) && [[ ! -w "$install_dir" ]]; then
    __fail "global install requires existing permission to write $install_dir; rerun explicitly with suitable privileges"
  fi
else
  install_dir=$USER_INSTALL_DIR
fi

temp_root="${TMPDIR:-${HOME}/.local/tmp}/pkmgr/pkmgr/runs"
mkdir -p -- "$temp_root"
temp_dir=$(mktemp -d "$temp_root/pkmgr-XXXXXX")
__cleanup() {
  [[ -n "${temp_dir:-}" && -d "$temp_dir" ]] && rm -r -- "$temp_dir"
}
trap __cleanup EXIT
trap 'exit 1' HUP INT TERM

if [[ "$VERSION" == latest ]]; then
  release_url="https://github.com/${REPOSITORY}/releases/latest/download"
else
  release_url="https://github.com/${REPOSITORY}/releases/download/${VERSION}"
fi
artifact="${BINARY_NAME}-${platform}-${arch}"
manifest="$temp_dir/sha256.txt"
binary="$temp_dir/$artifact"

__download() {
  local url=$1 destination=$2
  case "$url" in https://*) ;; *) __fail 'refusing non-HTTPS download URL' ;; esac
  if command -v curl >/dev/null 2>&1; then
    curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --max-redirs 10 --output "$destination" "$url"
  elif command -v wget >/dev/null 2>&1; then
    wget --quiet --https-only --max-redirect=10 --output-document="$destination" "$url"
  else
    __fail 'curl or wget is required to download the release'
  fi
}

__download "$release_url/sha256.txt" "$manifest" || __fail 'could not download release SHA-256 manifest'
__download "$release_url/$artifact" "$binary" || __fail "could not download release artifact $artifact"

expected_hash=$(awk -v name="$artifact" \
  '$2 == name { print $1; count++ } END { if (count != 1) exit 1 }' \
  "$manifest") || __fail "SHA-256 manifest has no unique entry for $artifact"
[[ "$expected_hash" =~ ^[[:xdigit:]]{64}$ ]] || __fail "invalid SHA-256 entry for $artifact"
if command -v sha256sum >/dev/null 2>&1; then
  actual_hash=$(sha256sum "$binary" | awk '{print $1}')
elif command -v shasum >/dev/null 2>&1; then
  actual_hash=$(shasum -a 256 "$binary" | awk '{print $1}')
else
  __fail 'sha256sum or shasum is required to verify the release'
fi
actual_hash=$(printf '%s' "$actual_hash" | tr '[:upper:]' '[:lower:]')
expected_hash=$(printf '%s' "$expected_hash" | tr '[:upper:]' '[:lower:]')
[[ "$actual_hash" == "$expected_hash" ]] || __fail "SHA-256 verification failed for $artifact"

mkdir -p -- "$install_dir"
install -m 0755 -- "$binary" "$install_dir/$BINARY_NAME"
"$install_dir/$BINARY_NAME" --version || __fail 'installed binary did not pass its version check'
printf 'Installed %s to %s\n' "$BINARY_NAME" "$install_dir/$BINARY_NAME"
