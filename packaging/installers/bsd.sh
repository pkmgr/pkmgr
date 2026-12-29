#!/usr/bin/env bash
# BSD entrypoint for the pkmgr installer.

set -euo pipefail
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
exec "$script_dir/install.sh" "$@"
