#!/bin/bash
set -euo pipefail

archive=
if (( $# )); then
    if [[ $# != 2 || $1 != --from-archive || ! -f $2 ]]; then
        echo "Usage: bash engine/mac.sh [--from-archive PATH_TO_1.5.6_SOURCE]" >&2
        exit 2
    fi
    case "$2" in
        /*) archive=$2 ;;
        *)  archive=$PWD/$2 ;;
    esac
fi

cd "$(dirname "$0")/.."
if [[ -n "${DK_ENGINE_ENV:-}" ]]; then source "$DK_ENGINE_ENV"; fi
export CARGO_TARGET_DIR="$PWD/.tools/base/target"
engine_dir="$PWD/.tools/engine"

if [[ -n "$archive" ]]; then
    mkdir -p .tools
    stage=$(mktemp -d "$PWD/.tools/mac-archive-build.XXXXXXXX")
    trap 'rm -rf -- "$stage"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    # Both overlay scripts resolve their workspace relative to their own file.
    # Snapshot their inputs so extraction and compilation use the same revision.
    cp -R engine "$stage/engine"
    cp "$archive" "$stage/source.tar.gz"
    python3 -E -B "$stage/engine/prepare.py" "$stage/source.tar.gz"
    python3 -E -B "$stage/engine/isolate.py"
    engine_dir="$stage/.tools/engine"
fi

cd "$engine_dir"
cargo build --offline --lib --features flutter,hwcodec,unix-file-copy-paste,screencapturekit
