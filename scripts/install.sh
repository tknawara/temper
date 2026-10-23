#!/bin/sh
# Install only the locally exported bytes; never download, rebuild or use sudo.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
artifact=${1:-${TEMPER_ARTIFACT_DIR:-"$root/dist/candidate"}}
prefix=${2:-${TEMPER_INSTALL_PREFIX:-"$HOME/.local"}}
if [ "$#" -gt 2 ]; then
    printf '%s\n' 'usage: scripts/install.sh [artifact-directory] [prefix]' >&2
    exit 2
fi
exec python3 "$root/dev/artifact.py" install "$artifact" "$prefix"
