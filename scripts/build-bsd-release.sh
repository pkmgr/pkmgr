#!/usr/bin/env bash
# shellcheck shell=bash
# - - - - - - - - - - - - - - - - - - - - - - - - -
##@Version           :  202612301205-git
# @@Author           :  Jason Hempstead
# @@Contact          :  git-admin@casjaysdev.pro
# @@License          :  WTFPL
# @@ReadME           :  README.md
# @@Copyright        :  Copyright: (c) 2026 Jason Hempstead, Casjays Developments
# @@Created          :  Wednesday, December 30, 2026 07:43 EST
# @@File             :  build-bsd-release.sh
# @@Description      :  Build and verify a supported BSD release target.
# @@Changelog        :  Add metadata and keep the target build workflow current.
# @@TODO             :  None
# @@Other            :  Builds only declared BSD release targets.
# @@Resource         :  AI.md PART 0 and PART 5
# @@Terminal App     :  no
# @@sudo/root        :  no
# @@Template         :  shell/bash
# - - - - - - - - - - - - - - - - - - - - - - - - -
# shellcheck disable=SC1001,SC1003,SC2001,SC2003,SC2016,SC2031,SC2090,SC2115,SC2120,SC2155,SC2199,SC2229,SC2317,SC2329
# - - - - - - - - - - - - - - - - - - - - - - - - -
VERSION="202612301205-git"

set -eo pipefail

target=${1:?target is required}
export VERSION=${2:?version is required}
export COMMIT_ID=${3:?commit id is required}
export BUILD_EPOCH=${4:?build epoch is required}
toolchain=$(sed -n 's/^channel = "\([^"]*\)"/\1/p' rust-toolchain.toml)
tmp_root=${TMPDIR:-$HOME/.local/tmp}
bsd_tmp=${RUNNER_TEMP:-$tmp_root/pkmgr/pkmgr}/bsd

rustup target add --toolchain "$toolchain" "$target"
rustup component add --toolchain "$toolchain" llvm-tools-preview

case "$target" in
x86_64-unknown-freebsd)
  sysroot="$bsd_tmp/freebsd/amd64/14.5"
  archive="$sysroot/base.txz"
  mkdir -p "$sysroot"
  if [[ ! -s $archive ]]; then
    curl -fL --retry 3 https://download.freebsd.org/releases/amd64/14.5-RELEASE/base.txz -o "$archive"
  fi
  printf '%s  %s\n' d16b68fe0e9e136ce67ab1084042c848bbffecd1eb295f206bd1c6785deb45a4 "$archive" | sha256sum -c -
  tar -xJf "$archive" -C "$sysroot" ./lib ./usr/include ./usr/lib ./usr/libdata
  env CC_x86_64_unknown_freebsd=clang CFLAGS_x86_64_unknown_freebsd="--target=x86_64-unknown-freebsd14.5 --sysroot=$sysroot" \
    cargo --config .cargo/release-paths.toml \
    --config 'target.x86_64-unknown-freebsd.linker="clang"' \
    --config "target.x86_64-unknown-freebsd.rustflags=[\"-C\",\
      \"target-feature=+crt-static\",\"-C\",\
      \"link-arg=--target=x86_64-unknown-freebsd14.5\",\"-C\",\
      \"link-arg=--sysroot=$sysroot\",\"-C\",\
      \"link-arg=-fuse-ld=lld\",\"-C\",\"link-arg=-static\"]" \
    build --release --target "$target"
  ;;
aarch64-unknown-freebsd)
  sysroot="$bsd_tmp/freebsd/arm64/14.5"
  archive="$sysroot/base.txz"
  mkdir -p "$sysroot"
  if [[ ! -s $archive ]]; then
    curl -fL --retry 3 https://download.freebsd.org/releases/arm64/aarch64/14.5-RELEASE/base.txz -o "$archive"
  fi
  printf '%s  %s\n' 4b7a61ed4ddbd598b5048d5800898ba0d43dcba4cdb12ba58302e0202eaa26aa "$archive" | sha256sum -c -
  tar -xJf "$archive" -C "$sysroot" ./lib ./usr/include ./usr/lib ./usr/libdata
  env CC_aarch64_unknown_freebsd=clang CFLAGS_aarch64_unknown_freebsd="--target=aarch64-unknown-freebsd14.5 --sysroot=$sysroot" \
    cargo --config .cargo/release-paths.toml \
    --config 'target.aarch64-unknown-freebsd.linker="clang"' \
    --config "target.aarch64-unknown-freebsd.rustflags=[\"-C\",\
      \"target-feature=+crt-static\",\"-C\",\
      \"link-arg=--target=aarch64-unknown-freebsd14.5\",\"-C\",\
      \"link-arg=--sysroot=$sysroot\",\"-C\",\
      \"link-arg=-fuse-ld=lld\",\"-C\",\"link-arg=-static\"]" \
    build --release --target "$target"
  ;;
x86_64-unknown-netbsd)
  sysroot="$bsd_tmp/netbsd/amd64/10.2"
  base_archive="$sysroot/base.tar.xz"
  comp_archive="$sysroot/comp.tar.xz"
  mkdir -p "$sysroot"
  if [[ ! -s $base_archive ]]; then
    curl -fL --retry 3 https://cdn.netbsd.org/pub/NetBSD/NetBSD-10.2/amd64/binary/sets/base.tar.xz -o "$base_archive"
  fi
  if [[ ! -s $comp_archive ]]; then
    curl -fL --retry 3 https://cdn.netbsd.org/pub/NetBSD/NetBSD-10.2/amd64/binary/sets/comp.tar.xz -o "$comp_archive"
  fi
  printf '%s  %s\n' \
    03e0876550f050776349cf487f73f313c9bad634bec1bcbf22ef0b297d1af61db587a3f08693adad2936adfa3663c6510e7d12a46fb806652cf904eb33c490be \
    "$base_archive" | sha512sum -c -
  printf '%s  %s\n' \
    9163f96f57e98e8de219034a5c74f5e3502385a8168f4da667408f98921f8bf4e4919775ccd06e3ea33ed93149c62b01f724f2d81bcf7e057ac0d8bfc5a4d51b \
    "$comp_archive" | sha512sum -c -
  tar -xJf "$base_archive" -C "$sysroot" ./lib ./usr/lib
  tar -xJf "$comp_archive" -C "$sysroot"
  if [[ -L "$sysroot/usr/include/machine" ]]; then
    [[ $(readlink "$sysroot/usr/include/machine") == amd64 ]]
  elif [[ ! -e "$sysroot/usr/include/machine" ]]; then
    ln -s amd64 "$sysroot/usr/include/machine"
  else
    printf 'Unexpected NetBSD machine include path: %s\n' "$sysroot/usr/include/machine" >&2
    exit 1
  fi
  env CC_x86_64_unknown_netbsd=clang CFLAGS_x86_64_unknown_netbsd="--target=x86_64-unknown-netbsd --sysroot=$sysroot" \
    cargo --config .cargo/release-paths.toml \
    --config 'target.x86_64-unknown-netbsd.linker="clang"' \
    --config "target.x86_64-unknown-netbsd.rustflags=[\"-C\",\
      \"target-feature=+crt-static\",\"-C\",\
      \"link-arg=--target=x86_64-unknown-netbsd\",\"-C\",\
      \"link-arg=--sysroot=$sysroot\",\"-C\",\
      \"link-arg=-fuse-ld=lld\",\"-C\",\"link-arg=-static\"]" \
    build --release --target "$target"
  ;;
*)
  printf 'Unsupported BSD release target: %s\n' "$target" >&2
  exit 2
  ;;
esac

binary="${CARGO_TARGET_DIR:-target}/$target/release/pkmgr"
bash scripts/check-bsd-linkage.sh "$target" "$binary"
