# DeskKite

DeskKite 是基于 RustDesk 的 macOS 和 Windows 远程桌面客户端。可以保存常用设备，打开远程控制或只读观看会话。

## 安装与更新

从 [最新发行版](https://github.com/syczk301/DeskKite/releases/latest) 下载对应平台的文件。发行页提供 SHA-256 校验值。

- macOS（Apple 芯片，12.3 及以上）打开 DMG，把 DeskKite 拖入「应用程序」。本版采用 ad hoc 签名，未经 Apple 公证。
- Windows x64 双击以 `-windows-x64-setup.exe` 结尾的安装包，在向导中选择安装目录。安装后可从开始菜单启动，在 Windows「设置 → 应用」中卸载。安装包未经代码签名。也可下载 ZIP，完整解压后运行 `DeskKite.exe`。

本次发行沿用应用内版本号 1.5.4，以日期区分安装包。已安装旧版的用户可从发行页手动下载本次更新。

## 从源码构建

本仓库的 `deskkite/` 收录了相对于上游的全部 DeskKite 源码改动、图标和构建使用的 Flutter Rust Bridge 绑定。`prepare-source.sh` 从固定的 [RustDesk 提交](https://github.com/rustdesk/rustdesk/tree/b98ff0cec91e0eac6c0247306b2db14f51198c91) 和该提交的子模块还原完整源码，应用本仓库中的文件，在 macOS 上还会获取 Sparkle 2.10.1 官方 SDK 并验证 SHA-256。

在 Apple 芯片 Mac 上配置 Xcode、Rust 1.81、Flutter 3.44.9、CocoaPods 和 vcpkg，并按上游 macOS 构建流程安装原生依赖后运行以下命令。

```sh
./prepare-source.sh DeskKite-source
cd DeskKite-source
python3 build.py --flutter --hwcodec --unix-file-copy-paste --screencapturekit
```

应用位于 `flutter/build/macos/Build/Products/Release/DeskKite.app`。发行者使用 macOS 钥匙串保存更新签名私钥。

Windows x64 可在 Git Bash 中运行同一源码准备脚本，再按上游 Windows Flutter 构建流程配置 Visual Studio C++、Flutter、Rust、LLVM 和 vcpkg。仓库包含 Windows 窗口、托盘和采集端改动，以及本版使用的 hwcodec 源码和 hbb_common 子模块改动。

使用 Inno Setup 6.7.4 打包 Windows x64 时，将分发 ZIP 完整解压，在仓库根目录运行以下命令。将路径替换为包含 `DeskKite.exe` 的目录。

```powershell
ISCC.exe "/DPayloadDir=D:\build\DeskKite" installer\windows.iss
```

## 许可

DeskKite 遵循 [GNU AGPL v3](LICENSE)。RustDesk 的版权归其原作者和贡献者所有。Sparkle 使用 [其随附许可](Sparkle-LICENSE)。
