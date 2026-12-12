$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot\.."
$env:ANDROID_HOME="$env:LOCALAPPDATA\Android\Sdk"
$bin="$pwd\android-ndk-r27d\toolchains\llvm\prebuilt\windows-x86_64\bin"
$env:CC_aarch64_linux_android="$bin\aarch64-linux-android26-clang.cmd"
$env:AR_aarch64_linux_android="$bin\llvm-ar.exe"
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$env:CC_aarch64_linux_android
cargo build -p dk-core --target aarch64-linux-android
if($LASTEXITCODE){exit 1}
$dst='apps\android\app\src\main\jniLibs\arm64-v8a'
New-Item -Force -ItemType Directory $dst | Out-Null
Copy-Item target\aarch64-linux-android\debug\libdk_core.so $dst
$gradle=(Get-ChildItem "$env:USERPROFILE\.gradle\wrapper\dists\gradle-9.0.0-bin" -Filter gradle.bat -Recurse | Select-Object -First 1).FullName
Copy-Item arm-target\aarch64-linux-android\debug\liblibrustdesk.so "$dst\libdk_engine.so"
Copy-Item "$bin\..\sysroot\usr\lib\aarch64-linux-android\libc++_shared.so" $dst
& "$bin\llvm-strip.exe" --strip-unneeded "$dst\libdk_engine.so" "$dst\libdk_core.so"
if($LASTEXITCODE){exit 1}
cd apps\android
& $gradle --offline --console=plain assembleDebug
exit $LASTEXITCODE
