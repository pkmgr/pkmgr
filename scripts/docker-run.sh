#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
PROJECT_NAME="${PROJECT_NAME:-$(sed -n 's/^name = "\([^"]*\)"/\1/p' "$project_root/Cargo.toml" | head -n 1)}"
export PROJECT_IMAGE="${PROJECT_IMAGE:-casjaysdev/rust:latest}"
rust_toolchain="$(sed -n 's/^channel = "\([^"]*\)"/\1/p' "$project_root/rust-toolchain.toml")"
docker_timeout="${DOCKER_TIMEOUT:-3600}"

if [[ -z "$PROJECT_NAME" || -z "$rust_toolchain" || $# -eq 0 ]]; then
  printf 'Usage: %s [docker run arguments and image command... ]\n' "${0##*/}" >&2
  exit 64
fi

docker_args=()
while (($#)); do
  case "$1" in
    --rm|--no-healthcheck)
      shift
      ;;
    --name)
      shift
      (($#)) && shift
      ;;
    *)
      docker_args+=("$1")
      shift
      ;;
  esac
done

if ((${#docker_args[@]} == 0)); then
  printf 'A Docker image and command are required.\n' >&2
  exit 64
fi

exec timeout -k 30 "$docker_timeout" docker run --rm --no-healthcheck \
  --name "${PROJECT_NAME}-$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \n' | cut -c1-8)" \
  --memory="${DOCKER_MEM:-8g}" \
  --cpus="${DOCKER_CPUS:-2}" \
  --cpu-shares="${DOCKER_CPU_SHARES:-256}" \
  -e "RUSTUP_TOOLCHAIN=$rust_toolchain" \
  "${docker_args[@]}"
