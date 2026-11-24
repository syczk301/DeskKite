# DeskKite for macOS

DeskKite 是基于 RustDesk 的 Apple 芯片远程桌面客户端。可以保存常用设备，打开远程控制或只读观看会话。

## 安装与更新

从 [GitHub Releases](https://github.com/syczk301/DeskKite/releases/tag/sparkle) 下载 DMG，把 DeskKite 拖入「应用程序」。系统要求为 Apple 芯片和 macOS 12.3 或更高版本。1.5.3 用户需要手动安装一次 1.5.4。

打开 DeskKite，在「设置 → 关于」或应用菜单中选择「检查更新…」。更新源公开，无需登录 GitHub。Sparkle 使用应用内置的 Ed25519 公钥验证更新清单和 ZIP 包。此版本采用 macOS ad hoc 签名，未经 Apple 公证。

## 从源码构建

本仓库的 `deskkite/` 收录了相对于上游的全部 DeskKite 源码改动、图标和构建使用的 Flutter Rust Bridge 绑定。`prepare-source.sh` 从固定的 [RustDesk 提交](https://github.com/rustdesk/rustdesk/tree/b98ff0cec91e0eac6c0247306b2db14f51198c91) 和该提交的子模块还原完整源码，应用本仓库中的文件，并验证 Sparkle 2.10.1 官方 SDK 的 SHA-256。

在 Apple 芯片 Mac 上配置 Xcode、Rust 1.81、Flutter 3.44.9、CocoaPods 和 vcpkg，并按上游 macOS 构建流程安装原生依赖后运行以下命令。

```sh
./prepare-source.sh DeskKite-source
cd DeskKite-source
python3 build.py --flutter --hwcodec --unix-file-copy-paste --screencapturekit
```

应用位于 `flutter/build/macos/Build/Products/Release/DeskKite.app`。发行者使用 macOS 钥匙串保存更新签名私钥。

## 许可

DeskKite 遵循 [GNU AGPL v3](LICENSE)。RustDesk 的版权归其原作者和贡献者所有。Sparkle 使用 [其随附许可](Sparkle-LICENSE)。
