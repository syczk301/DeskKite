#!/bin/bash
set -euo pipefail
project="$(cd "$(dirname "$0")" && pwd)"
dest="${1:?Usage: prepare-source.sh NEW_DIRECTORY}"
mkdir "$dest"
dest="$(cd "$dest" && pwd)"
revision=b98ff0cec91e0eac6c0247306b2db14f51198c91
git -C "$dest" init -q
git -C "$dest" fetch -q --depth=1 https://github.com/rustdesk/rustdesk.git "$revision"
git -C "$dest" checkout -q --detach "$revision"
git -C "$dest" submodule update --init --depth=1 --recursive
cp -R "$project/deskkite/." "$dest/"
if [[ "$(uname -s)" != Darwin ]]; then
    exit 0
fi

archive="$(mktemp -t deskkite-sparkle)"
trap 'rm -f "$archive"' EXIT
curl -fL --retry 3 https://github.com/sparkle-project/Sparkle/releases/download/2.10.1/Sparkle-2.10.1.tar.xz -o "$archive"
printf '%s  %s\n' 1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27 "$archive" | shasum -a 256 -c -
vendor="$dest/flutter/macos/Vendor/Sparkle"
mkdir -p "$vendor"
tar -xf "$archive" -C "$vendor" ./Sparkle.framework ./LICENSE
