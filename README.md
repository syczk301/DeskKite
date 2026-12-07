<img src="deskkite/flutter/assets/desklink-icon.png" alt="" width="72" height="72">

# DeskKite

DeskKite 是一款基于 RustDesk 的远程桌面应用，支持 macOS 和 Windows。把自己的电脑添加到「我的设备」，以后点击设备封面就能连接桌面。只想看另一台电脑的画面时，可以选择「观看模式」，鼠标和键盘输入会留在本机。

## 下载与安装

| 平台 | 下载 1.5.6 · 2026-12-08 | 安装方法 |
| --- | --- | --- |
| Windows x64 | [EXE 安装包][win-setup] | 双击打开向导，选择安装目录。安装后从开始菜单启动，可在系统「设置 → 应用」中卸载。 |
| Windows x64 免安装版 | [ZIP 压缩包][win-zip] | 完整解压到一个文件夹，双击其中的 `DeskKite.exe`，保留同目录的 DLL 和 `data` 文件夹。 |
| macOS 12.3 及以上（Apple 芯片） | [DMG 安装包][mac-dmg] | 打开 DMG，将 DeskKite 拖入「应用程序」。 |

此版本的 Windows 安装程序未做代码签名，macOS 应用采用 ad hoc 签名，未经 Apple 公证。下载后可用 [SHA-256 校验清单][checksums] 核对文件。两端均可从「设置 → 关于 → 检查更新」获取新版，也可以访问[最新发行页][latest]。Windows 下载后会核对 SHA-256，再由你启动安装向导。升级前请结束远控会话，使用系统服务的电脑请选择管理员安装并沿用原目录。

## 同账号设备

此版本预置 DeskKite 的私有服务器配置，注册需要邀请码。登录同一账号后，「设备总览」会显示本机和同步设备。点击同步设备封面即可通过短时、一次性的连接凭证验证身份。被控端的手动确认、双重验证及系统登录要求仍然有效。手动添加的设备只保存在本机。

登录和同步会向账号服务发送设备 ID、名称、系统类型和安装标识。直连失败时可能通过中继传输加密数据。请仅在信任该服务时使用账号功能。发行包不包含个人登录状态或邀请码。

## 手动连接自己的电脑

1. 在两台电脑上打开 DeskKite。在要被控制的电脑上，进入「设置」，从「本机连接信息」查看设备 ID。
2. 在用来操作的电脑上，打开「我的设备 → 添加设备」，输入刚才的 ID。设备列表保存在当前电脑上。
3. 选择这台设备，点击封面，并按提示完成连接验证。需要只读访问时，改点封面下方的「观看模式」。

## 远控窗口

- **切换显示器**　远端连接多台显示器时，点击窗口顶部对应的显示器即可切换。远端能读取到型号时，标签也会显示型号。
- **调整画质和帧率**　在右侧「控制中心」调整画质，目标码率可选 8、15、20、30 Mbps。支持高刷的 Windows 被控端可选最高 160 FPS，实际帧率取决于屏幕内容、两端性能和网络。
- **查看连接状态**　点击顶部的信号图标，可查看网络延时、帧率和带宽占用，便于判断当前画面的流畅程度。

## 从源码构建

希望直接阅读本版全部代码，可以下载[完整源码包][source]。Git 仓库里的 `deskkite/` 保存了 DeskKite 对上游的修改。要在本地继续开发，可在 macOS 终端或 Windows Git Bash 中运行以下命令，还原脚本会创建一个新的 `DeskKite-source` 目录。

```bash
git clone https://github.com/syczk301/DeskKite.git
cd DeskKite
./prepare-source.sh DeskKite-source
cd DeskKite-source
```

脚本会检出[固定的 RustDesk 提交][upstream]和子模块，再应用 DeskKite 的代码、图标和 Flutter Rust Bridge 绑定。在 macOS 上，脚本还会下载 Sparkle 2.10.1 SDK 并校验 SHA-256。

### macOS

开发环境使用 Xcode、Rust 1.81、Flutter 3.44.9、CocoaPods 和 vcpkg。配置好原生依赖及 `VCPKG_ROOT` 后，在还原出的源码目录运行。

```bash
python3 build.py --flutter --hwcodec --unix-file-copy-paste --screencapturekit
```

产物位于 `flutter/build/macos/Build/Products/Release/DeskKite.app`。

### Windows

配置 Visual Studio 的「使用 C++ 的桌面开发」工作负载、Flutter、Rust、Python、LLVM 和 vcpkg。安装 x64 原生依赖并设置 `VCPKG_ROOT` 后，在还原出的源码目录运行。

```powershell
python build.py --flutter --hwcodec --vram --skip-portable-pack
```

Windows x64 构建会用 Git 拉取固定版本的 RustDeskTempTopMostWindow，并用 VS 2022 v143 编译防窥组件。请将 `WindowInjection.dll` 和 `WindowInjection.LICENSE.txt` 一同打入 ZIP 和安装包。

x64 客户端输出到 `flutter/build/windows/x64/runner/Release/`。制作可选安装目录的 EXE 时，使用 Inno Setup 6.7.4，在含有 `installer/` 的 Git 仓库根目录运行以下命令。将示例路径替换为包含 `DeskKite.exe`、DLL 和 `data` 的完整分发目录。

```powershell
ISCC.exe "/DPayloadDir=D:\build\DeskKite" installer\windows.iss
```

## 开源许可

DeskKite 基于 [RustDesk](https://github.com/rustdesk/rustdesk) 开发，采用 [GNU AGPL v3](LICENSE)。macOS 更新组件 Sparkle 使用[随附许可](Sparkle-LICENSE)。

[latest]: https://github.com/syczk301/DeskKite/releases/latest
[win-setup]: https://github.com/syczk301/DeskKite/releases/download/v1.5.6-20261208/DeskKite-1.5.6-20261208-windows-x64-setup.exe
[win-zip]: https://github.com/syczk301/DeskKite/releases/download/v1.5.6-20261208/DeskKite-1.5.6-20261208-windows-x64.zip
[mac-dmg]: https://github.com/syczk301/DeskKite/releases/download/v1.5.6-20261208/DeskKite-1.5.6-20261208-macOS-arm64.dmg
[checksums]: https://github.com/syczk301/DeskKite/releases/download/v1.5.6-20261208/SHA256SUMS.txt
[source]: https://github.com/syczk301/DeskKite/releases/download/v1.5.6-20261208/DeskKite-1.5.6-20261208-source.tar.gz
[upstream]: https://github.com/rustdesk/rustdesk/tree/b98ff0cec91e0eac6c0247306b2db14f51198c91
