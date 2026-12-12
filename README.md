## DeskKite 2.0.0

本次发布支持 Apple 芯片 Mac、Windows x64 和 Android ARM64。三端可使用同一 DeskKite 账号。桌面端登录后默认可接收同账号设备的连接，请只在可信设备上保持登录。

| 设备 | 下载 | 安装提示 |
| --- | --- | --- |
| macOS · Apple 芯片 | [DMG 安装包](https://github.com/syczk301/DeskKite/releases/download/v2.0.0/DeskKite-macOS-arm64.dmg) | 打开映像并运行「安装或恢复 DeskKite」。采用本地签名，未经 Apple 公证。更新后可能需要重新授权屏幕录制和辅助功能。 |
| Windows · x64 | [安装程序](https://github.com/syczk301/DeskKite/releases/download/v2.0.0/DeskKite-Windows-x64-setup.exe) 或 [便携包](https://github.com/syczk301/DeskKite/releases/download/v2.0.0/DeskKite-Windows-x64.zip) | 未使用 Authenticode 签名。便携版请完整解压后运行 DeskKitePreview.exe。 |
| Android · ARM64，9 及以上 | [APK 安装包](https://github.com/syczk301/DeskKite/releases/download/v2.0.0/DeskKite-Android-arm64.apk) | 正式版使用独立包名和发行签名，可与测试版共存。第一次打开需要重新登录。 |

### 本版变化

- Mac 和 Windows 在独立窗口中远控，默认最大化。切换显示器时保留上一帧，避免画面空白。关闭远控窗口前可确认断开或继续连接。
- 点击顶栏信号图标查看网络信息。控制中心高亮当前码率与帧率设置。
- Mac 支持从程序坞和菜单栏切换窗口，Windows 支持通知区域常驻。关闭主窗口后仍可接收连接，彻底退出请使用「退出 DeskKite」。
- Android 支持远控电脑、文件传输，以及经系统授权后向同账号设备共享手机画面。

### 升级与校验

从 1.x 或 2.x 测试版升级，请先结束会话并退出旧客户端，保留原版以便回退。1.x 用户建议选择单独目录，避免覆盖旧服务或应用。旧客户端可能无法在应用内发现此版本，请从本页手动下载。2.0.0 起可检查 2.x 正式更新。

下载后可对照 [SHA256SUMS.txt](https://github.com/syczk301/DeskKite/releases/download/v2.0.0/SHA256SUMS.txt) 核对文件。Android 发行证书 SHA-256 为 `5b6f78b51eb3f97d841b828f9aea4115dd951d8eed03b7e76439134c694874bf`。

[客户端源码与构建说明](https://github.com/syczk301/DeskKite/tree/v2.0.0) · [引擎基础源码](https://github.com/syczk301/DeskKite/releases/download/v1.5.6-20261208/DeskKite-1.5.6-20261208-source.tar.gz)

## 从源码构建

本仓库的 v2.0.0 标签包含桌面和 Android 客户端、引擎补丁、安装器及构建脚本。客户端采用 AGPL-3.0，详见 LICENSE。引擎以本页链接的 1.5.6 源码包为基础，所需 SHA-256 记录在 engine/archive.sha256。保留该归档原样，以下命令从干净的源码目录运行。不要把用户配置、签名文件或构建缓存加入源码。

### 通用准备

使用 Python 3、Cargo 和 Rust 1.92 或兼容版本。先运行 `cargo fetch --locked`、`cargo test --workspace --locked`。脚本默认离线构建，请提前准备 Cargo、Gradle 和平台依赖缓存。引擎构建需要基础版本使用的原生编解码库、LLVM 和 vcpkg 依赖。引擎与客户端使用独立的工具链。

```sh
python3 engine/prepare.py /path/to/DeskKite-1.5.6-20261208-source.tar.gz
python3 engine/isolate.py
```

### macOS

安装 Xcode 和命令行工具。可用 DK_ENGINE_ENV 指定引擎构建环境脚本，设置 vcpkg、编译器与 Cargo 路径。先构建引擎，再用当前工作区的 Rust 工具链构建 GPUI 客户端和安装器。

```sh
bash engine/mac.sh
python3 installer/build-mac.py
export DK_STAGE="$PWD/stage"
bash installer/preview-mac.sh
python3 installer/mac-setup.py "$DK_STAGE"
hdiutil create -srcfolder "$DK_STAGE" -volname DeskKite -format UDZO DeskKite-macOS-arm64.dmg
```

### Windows

准备 Visual Studio C++ 构建工具与 Windows SDK。设置 TOOLS 指向含 cargo-cache、vcpkg 的工具链目录。使用 `engine\windows.cmd` 构建引擎，运行 `python installer\build-windows.py` 和 `installer\windows.cmd`。脚本保留历史内部名称，发布时把生成的 setup.exe 和 ZIP 分别命名为 DeskKite-Windows-x64-setup.exe 和 DeskKite-Windows-x64.zip。

### Android

使用 JDK 17、Android SDK 35、NDK r27d、Gradle 9.0、Rust aarch64-linux-android 目标。准备 TOOLS 后，在 Windows 上运行 engine/android-deps.ps1 和 engine/mobile.cmd。installer/android.ps1 中的 Rust 构建与原生库拷贝步骤会把 libdk_core.so、libdk_engine.so 和 libc++_shared.so 放入 app/src/main/jniLibs/arm64-v8a。正式构建时在 apps/android 运行 `gradle assembleRelease`，用自己的发行证书和 Android SDK 的 apksigner 签名并验证。正式应用 ID 为 dev.deskkite.client。内部命名空间保留以兼容原生接口。
