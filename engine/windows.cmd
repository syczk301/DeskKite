@echo off
setlocal
cd /d "%~dp0..\.tools\engine" || exit /b 1
if not defined TOOLS set "TOOLS=%USERPROFILE%\DeskKiteToolchains"
set "CARGO_HOME=%TOOLS%\cargo-cache"
set "RUSTUP_TOOLCHAIN=1.81.0"
set "VCPKG_ROOT=%TOOLS%\vcpkg"
set "VCPKG_DEFAULT_TRIPLET=x64-windows-static"
set "VCPKG_DEFAULT_HOST_TRIPLET=x64-windows-static"
set "LIBCLANG_PATH=%VCPKG_ROOT%\downloads\tools\clang\clang-15.0.6\bin"
set "PATH=%LIBCLANG_PATH%;%PATH%"
cargo build --offline --lib --features flutter,hwcodec,vram -j 5 || exit /b 1
