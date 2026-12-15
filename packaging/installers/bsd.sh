#!/usr/bin/env bash
# FreeBSD entrypoint for the pkmgr installer.

set -euo pipefail
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
exec "$script_dir/install.sh" "$@"
