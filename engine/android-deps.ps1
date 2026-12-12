# Run after prepare.py and isolate.py. All cross-build outputs stay under Preview.
$ErrorActionPreference="Stop"
Set-Location "$PSScriptRoot\.."
$v=Join-Path $env:TOOLS 'vcpkg'
$env:ANDROID_NDK_HOME="$pwd\android-ndk-r27d"
$env:ANDROID_NDK_ROOT=$env:ANDROID_NDK_HOME
$env:VCPKG_MAX_CONCURRENCY=6
if (!(Test-Path .tools\mobile)) {
    New-Item -Type Directory .tools\mobile | Out-Null
    tar.exe --exclude=target --exclude=.git -cf .tools\mobile-base.tar -C .tools\engine .
    if($LASTEXITCODE){throw "Cannot stage engine"}
    tar.exe -xf .tools\mobile-base.tar -C .tools\mobile
    if($LASTEXITCODE){throw "Cannot unpack engine"}
}
python engine\mobile.py
if($LASTEXITCODE){throw "Preview overlay failed"}
& "$v\vcpkg.exe" install opus:arm64-android libyuv:arm64-android libvpx:arm64-android aom:arm64-android cpu-features:arm64-android libsodium:arm64-android --x-install-root="$pwd\arm\installed" --x-buildtrees-root="$pwd\arm\build" --x-packages-root="$pwd\arm\packages" --host-triplet=x64-windows-static --overlay-triplets="$pwd\engine\triplets" --overlay-ports="$pwd\.tools\engine\res\vcpkg" --disable-metrics
exit $LASTEXITCODE
