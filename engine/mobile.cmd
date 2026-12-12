@echo off
setlocal
cd /d "%~dp0.." || exit /b 1
if not defined TOOLS set "TOOLS=%USERPROFILE%\DeskKiteToolchains"
set "CARGO_HOME=%TOOLS%\cargo-cache"
set "RUSTUP_TOOLCHAIN=1.81.0"
set "VCPKG_ROOT=%CD%\arm"
set "ANDROID_NDK_HOME=%CD%\android-ndk-r27d"
set "ANDROID_NDK_ROOT=%ANDROID_NDK_HOME%"
set "LIBCLANG_PATH=%TOOLS%\vcpkg\downloads\tools\clang\clang-15.0.6\bin"
set "BIN=%ANDROID_NDK_HOME%\toolchains\llvm\prebuilt\windows-x86_64\bin"
set "CC_aarch64_linux_android=%BIN%\aarch64-linux-android28-clang.cmd"
set "CXX_aarch64_linux_android=%BIN%\aarch64-linux-android28-clang++.cmd"
set "AR_aarch64_linux_android=%BIN%\llvm-ar.exe"
set "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=%CC_aarch64_linux_android%"
set "CC_aarch64_linux_android=clang.exe"
set "CFLAGS_aarch64_linux_android=--target=aarch64-linux-android28"
set "AR_aarch64_linux_android=llvm-ar.exe"
set "SODIUM_LIB_DIR=%VCPKG_ROOT%\installed\arm64-android\lib"
set "CARGO_PROFILE_DEV_DEBUG=0"
set "ANDROID_NDK=%ANDROID_NDK_HOME%"
set "OPENSSL_NO_VENDOR=0"
set "PATH=%TOOLS%\vcpkg\downloads\tools\msys2\9181087bf6e6a4f1\usr\bin;%BIN%;%LIBCLANG_PATH%;%PATH%"
set "CARGO_TARGET_DIR=%CD%\arm-target"
if not exist "%SODIUM_LIB_DIR%\liblibsodium.a" copy "%SODIUM_LIB_DIR%\libsodium.a" "%SODIUM_LIB_DIR%\liblibsodium.a" || exit /b 1
if not exist "%SODIUM_LIB_DIR%\libsodium.lib" for /d %%R in ("%CARGO_HOME%\registry\src\*") do if exist "%%R\libsodium-sys-0.2.7\msvc\x64\Debug\v142\libsodium.lib" copy "%%R\libsodium-sys-0.2.7\msvc\x64\Debug\v142\libsodium.lib" "%SODIUM_LIB_DIR%\"
cd .tools\mobile || exit /b 1
cargo build --locked --lib --target aarch64-linux-android --features flutter,mediacodec -j 6
