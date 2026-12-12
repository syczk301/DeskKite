#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
out="${DK_STAGE:-$PWD/dist}/DeskKite.app"
pin=.tools/mac-signing-identity
remember=false
use_certificate=true
identity=-
video=metal
if [[ ${1-} == --pixel-video ]]; then
  video=pixels
  shift
fi
if (( $# )); then
  if [[ $# != 2 || $1 != --remember-identity ]]; then
    echo "Usage: bash installer/preview-mac.sh [--pixel-video] [--remember-identity CERTIFICATE_SHA1]" >&2
    exit 2
  fi
  remember=true
  requested=$2
elif [[ ${DK_SIGN_IDENTITY+x} ]]; then
  requested=$DK_SIGN_IDENTITY
elif [[ -f "$pin" || -L "$pin" ]]; then
  requested=$(cat "$pin")
elif [[ -e "$pin" ]]; then
  echo "Expected a file containing the signing certificate fingerprint at $pin." >&2
  exit 2
else
  use_certificate=false
fi
if "$use_certificate"; then
  if [[ ! "$requested" =~ ^[[:xdigit:]]{40}$ ]]; then
    echo "The signing identity must be a full signing certificate SHA-1 fingerprint." >&2
    exit 2
  fi
  identity=$(printf '%s' "$requested" | tr 'a-f' 'A-F')
  if ! security find-identity -v -p codesigning | awk -v key="$identity" '$2==key {ok=1} END {exit !ok}'; then
    echo "Requested signing identity unavailable. Check the certificate and its private key in Keychain Access." >&2
    exit 2
  fi
fi
if "$remember"; then
  mkdir -p .tools
  if [[ -e "$pin" || -L "$pin" ]]; then
    if [[ -f "$pin" && "$(cat "$pin")" == "$identity" ]]; then
      echo "This signing certificate is already selected for Preview builds."
      exit 0
    fi
    echo "A signing selection already exists at $pin. To rotate certificates, update that file explicitly." >&2
    exit 2
  fi
  tmp=$(mktemp ".tools/.mac-signing-identity.XXXXXXXX")
  trap 'rm -f "$tmp"' EXIT
  printf '%s\n' "$identity" > "$tmp"
  ln "$tmp" "$pin"
  echo "Preview builds in this checkout will use the selected signing certificate."
  exit 0
fi
# Read the version from the locally built executable before creating the bundle.
version=$(target/debug/dk-desktop --preview-version)
if [[ ! "$version" =~ ^(2[.](0|[1-9][0-9]*)[.](0|[1-9][0-9]*))$ ]]; then
  echo "The desktop build did not report a valid DeskKite preview version." >&2
  exit 2
fi
short_version=${BASH_REMATCH[1]}
mkdir -p "$(dirname "$out")"
mkdir "$out"
# This invocation owns the newly created bundle. Discard it if signing or loading fails.
trap 'if (( $? != 0 )); then rm -rf -- "$out"; fi' EXIT
mkdir -p "$out/Contents/"{MacOS,Resources}
cp target/debug/dk-desktop "$out/Contents/MacOS/DeskKitePreview"
cp .tools/base/target/debug/liblibrustdesk.dylib "$out/Contents/MacOS/libdk_engine.dylib"
# Inspect the copied library so that swapping the build-cache file cannot change this check.
lan_symbol=$(python3 -B engine/lan_route.py)
exports=$(/usr/bin/nm -gjU "$out/Contents/MacOS/libdk_engine.dylib")
if ! grep -Fxq "_$lan_symbol" <<< "$exports" || grep -Fxq '_DK_QA_LAN_SOURCE' <<< "$exports"; then
  echo "引擎缺少当前局域网修复，或属于压测构建。请重新生成并编译 DeskKite 引擎。" >&2
  exit 2
fi
strip -S "$out/Contents/MacOS/libdk_engine.dylib"
install_name_tool -id @loader_path/libdk_engine.dylib "$out/Contents/MacOS/libdk_engine.dylib"
cp design/AppIcon.icns "$out/Contents/Resources/AppIcon.icns"
cat > "$out/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>dev.deskkite.preview</string>
<key>CFBundleName</key><string>DeskKite</string>
<key>CFBundleDisplayName</key><string>DeskKite</string>
<key>CFBundleExecutable</key><string>DeskKitePreview</string>
<key>CFBundleShortVersionString</key><string>$short_version</string>
<key>DeskKitePreviewVersion</key><string>$version</string>
<key>CFBundleVersion</key><string>20004</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>NSHighResolutionCapable</key><true/>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
PLIST
codesign --force -s "$identity" "$out/Contents/MacOS/libdk_engine.dylib"
codesign --force -s "$identity" "$out"
codesign --verify --strict --deep "$out"
if ! capability=$("$out/Contents/MacOS/DeskKitePreview" --check-install-engine); then
  echo "无法加载打包后的远控引擎，请检查架构、依赖库以及引擎接口。" >&2
  exit 2
fi
# Check the signed pair. A plain cargo build can silently replace the Metal
# executable with a pixel-only build while leaving all library exports intact.
if [[ "$capability" != "video=$video" ]]; then
  echo "视频路径不匹配。请使用 installer/build-mac.py 重新构建。兼容构建和打包均需指定 --pixel-video。" >&2
  exit 2
fi
if [[ "$video" == metal ]] && {
  ! grep -Fxq '_dk_video_surface' <<< "$exports" ||
  ! grep -Fxq '_dk_enable_video_surfaces' <<< "$exports"
}; then
  echo "引擎缺少 Metal 视频接口，请重新构建引擎。" >&2
  exit 2
fi
echo "Verified Preview video path: $video"
# macOS remembers privacy grants against the installed build's designated requirement.
installed="/Applications/DeskKite.app"
if [[ -d "$installed" ]]; then
  requirement=$(codesign -d -r- "$installed" 2>&1 | sed -n 's/^#\{0,1\} *designated => //p') || requirement=
  if [[ -n "$requirement" ]] && ! codesign -v -R="$requirement" "$out" 2>/dev/null; then
    echo "提示：候选版与已安装的 DeskKite 的签名身份不同。替换后可能需要重新授权录屏和键鼠。固定开发签名见 README。" >&2
  fi
fi
