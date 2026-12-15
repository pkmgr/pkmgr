#!/bin/sh
set -eu

export PKMGR_CONTAINER=1

if [ "$#" -eq 0 ]; then
  set -- "${PROJECT_NAME:?PROJECT_NAME must be set}" --help
elif [ "$1" != "${PROJECT_NAME:?PROJECT_NAME must be set}" ]; then
  set -- "$PROJECT_NAME" "$@"
fi

exec "$@"
