@echo off
setlocal
cd /d "%~dp0.."
set "ANDROID_HOME=%LOCALAPPDATA%\Android\Sdk"
set "BIN=%CD%\android-ndk-r27d\toolchains\llvm\prebuilt\windows-x86_64\bin"
set "CC_aarch64_linux_android=%BIN%\aarch64-linux-android26-clang.cmd"
set "AR_aarch64_linux_android=%BIN%\llvm-ar.exe"
set "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=%CC_aarch64_linux_android%"
cargo build -p dk-core --target aarch64-linux-android || exit /b 1
set "DEST=apps\android\app\src\main\jniLibs\arm64-v8a"
if not exist "%DEST%" mkdir "%DEST%"
copy /y target\aarch64-linux-android\debug\libdk_core.so "%DEST%\" || exit /b 1
copy /y arm-target\aarch64-linux-android\debug\liblibrustdesk.so "%DEST%\libdk_engine.so" || exit /b 1
copy /y "%BIN%\..\sysroot\usr\lib\aarch64-linux-android\libc++_shared.so" "%DEST%\" || exit /b 1
"%BIN%\llvm-strip.exe" --strip-unneeded "%DEST%\libdk_engine.so" "%DEST%\libdk_core.so" || exit /b 1
cd apps\android
for /r "%USERPROFILE%\.gradle\wrapper\dists\gradle-9.0.0-bin" %%G in (gradle.bat) do if exist "%%G" call "%%G" --offline --console=plain assembleDebug
