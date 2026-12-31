#!/usr/bin/env bash
set -eo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
PROJECT_NAME="${PROJECT_NAME:-$(sed -n 's/^name = "\([^"]*\)"/\1/p' "$project_root/Cargo.toml" | head -n 1)}"
export PROJECT_IMAGE="${PROJECT_IMAGE:-casjaysdev/rust:latest}"
rust_toolchain="$(sed -n 's/^channel = "\([^"]*\)"/\1/p' "$project_root/rust-toolchain.toml")"
project_org="$(sed -n 's/^project_org:[[:space:]]*//p' "$project_root/IDEA.md" | head -n 1)"
internal_name="$(sed -n 's/^internal_name:[[:space:]]*//p' "$project_root/IDEA.md" | head -n 1)"
docker_timeout="${DOCKER_TIMEOUT:-3600}"

if [[ -z "$PROJECT_NAME" || -z "$rust_toolchain" || -z "$project_org" || -z "$internal_name" || $# -eq 0 ]]; then
  printf 'Usage: %s [docker run arguments and image command... ]\n' "${0##*/}" >&2
  exit 64
fi

project_tmp_root="${TMPDIR:-$HOME/.local/tmp}/$project_org/$internal_name"
cargo_home="$project_tmp_root/rust/cargo"
rustup_home="$project_tmp_root/rust/rustup"
sccache_dir="$project_tmp_root/rust/sccache"
cargo_target_dir="$project_tmp_root/rust/target"
mkdir -p "$cargo_home/registry" "$cargo_home/git" "$rustup_home" "$sccache_dir" "$cargo_target_dir"
toolchain_path=""
if [[ -d "$rustup_home/toolchains" ]]; then
  toolchain_path="$(find "$rustup_home/toolchains" -mindepth 1 -maxdepth 1 -type d -name "$rust_toolchain-*" -print -quit)"
fi
if [[ -z "$toolchain_path" ]]; then
  timeout -k 30 "$docker_timeout" docker run --rm --no-healthcheck \
    --name "${PROJECT_NAME}-$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \n' | cut -c1-8)" \
    --user "$(id -u):$(id -g)" \
    -v "$rustup_home:/tmp/rustup-cache" \
    -e HOME=/tmp \
    --entrypoint "" \
    "$PROJECT_IMAGE" sh -c 'cp -R /usr/local/share/rustup/. /tmp/rustup-cache/'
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

for index in "${!docker_args[@]}"; do
  if [[ "${docker_args[$index]}" == "$PROJECT_IMAGE" || "${docker_args[$index]}" == casjaysdev/rust:* ]]; then
    docker_args=("${docker_args[@]:0:index}" --entrypoint "" "${docker_args[@]:index}")
    break
  fi
done

exec timeout -k 30 "$docker_timeout" docker run --rm --no-healthcheck \
  --name "${PROJECT_NAME}-$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \n' | cut -c1-8)" \
  --user "$(id -u):$(id -g)" \
  --memory="${DOCKER_MEM:-8g}" \
  --cpus="${DOCKER_CPUS:-2}" \
  --cpu-shares="${DOCKER_CPU_SHARES:-256}" \
  -v "$cargo_home/registry:/usr/local/share/cargo/registry" \
  -v "$cargo_home/git:/usr/local/share/cargo/git" \
  -v "$rustup_home:/usr/local/share/rustup" \
  -v "$cargo_target_dir:$cargo_target_dir" \
  -v "$sccache_dir:/sccache" \
  -e HOME=/tmp \
  -e SCCACHE_DIR=/sccache \
  -e CARGO_HOME=/usr/local/share/cargo \
  -e RUSTUP_HOME=/usr/local/share/rustup \
  -e CARGO_TARGET_DIR="$cargo_target_dir" \
  -e CARGO_INCREMENTAL=0 \
  -e RUSTC_WRAPPER=sccache \
  -e "RUSTUP_TOOLCHAIN=$rust_toolchain" \
  "${docker_args[@]}"
