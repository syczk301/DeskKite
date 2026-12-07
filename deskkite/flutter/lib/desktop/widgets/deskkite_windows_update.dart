import 'dart:async';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher_string.dart';
import 'deskkite_windows_release.dart';

bool _open = false;
int _manual = 0;

Future<void> checkDeskKiteOnStartup(
    GlobalKey<NavigatorState> key, String version, String build) async {
  if (_manual != 0 || _open) return;
  try {
    final release = await WindowsRelease.latest();
    final context = key.currentState?.overlay?.context;
    if (context != null && _manual == 0 && release.newerThan(version, build)) {
      await showDeskKiteUpdate(context, version, build, release: release);
    }
  } catch (e) {
    debugPrint('DeskKite startup version check failed: ${e.runtimeType}');
  }
}

Future<void> showDeskKiteUpdate(
    BuildContext context, String version, String build,
    {WindowsRelease? release}) async {
  if (_open) return;
  if (release == null) _manual++;
  _open = true;
  try {
    await showDialog<void>(
        context: context,
        barrierDismissible: false,
        builder: (_) => _UpdateDialog(version, build, release));
  } finally {
    _open = false;
  }
}

class _UpdateDialog extends StatefulWidget {
  final String version, build;
  final WindowsRelease? initial;
  const _UpdateDialog(this.version, this.build, this.initial);
  @override
  State<_UpdateDialog> createState() => _UpdateState();
}

class _UpdateState extends State<_UpdateDialog> {
  WindowsRelease? release;
  HttpClient? client;
  File? package;
  double progress = 0;
  String? error;
  bool busy = true, opening = false;

  @override
  void initState() {
    super.initState();
    _check();
  }

  @override
  void dispose() {
    client?.close(force: true);
    final file = package;
    if (file != null && !opening) unawaited(_cleanup(file));
    super.dispose();
  }

  Future<void> _cleanup(File file) async {
    try {
      await file.parent.delete(recursive: true);
    } on FileSystemException catch (e) {
      debugPrint('DeskKite update cleanup failed: ${e.message}');
    }
  }

  Future<void> _check() async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final latest = widget.initial ?? await WindowsRelease.latest();
      if (latest.newerThan(widget.version, widget.build)) release = latest;
    } catch (e) {
      error = e is FormatException ? e.message : '无法连接 GitHub，请检查网络后重试。';
    } finally {
      if (mounted) {
        setState(() {
          busy = false;
        });
      }
    }
  }

  Future<void> _download() async {
    final http = HttpClient()
      ..userAgent = 'DeskKite-Windows'
      ..connectionTimeout = const Duration(seconds: 12);
    setState(() {
      error = null;
      client = http;
      progress = 0;
    });
    try {
      final file = await release!.download(http, (v) {
        if (mounted && (v - progress >= 0.01 || v == 1)) {
          setState(() => progress = v);
        }
      });
      if (!mounted) {
        await _cleanup(file);
        return;
      }
      package = file;
    } catch (e) {
      error = e is FormatException ? e.message : '下载失败，请检查网络或可用磁盘空间后重试。';
    } finally {
      if (mounted) {
        setState(() {
          client = null;
        });
      }
    }
  }

  Future<void> _install() async {
    setState(() {
      opening = true;
      error = null;
    });
    try {
      final file = package!;
      await release!.verify(file);
      if (!mounted) return;
      await Process.start(
          file.path, ['/DIR=${File(Platform.resolvedExecutable).parent.path}'],
          mode: ProcessStartMode.detached);
      if (mounted) Navigator.pop(context);
    } catch (e) {
      if (!mounted) return;
      if (e is FormatException) {
        await _cleanup(package!);
        package = null;
      }
      if (mounted) {
        setState(() {
          opening = false;
          error = e is FormatException ? e.message : '无法启动安装程序，请检查 Windows 权限。';
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final r = release;
    final downloading = client != null;
    return PopScope(
        canPop: !opening,
        child: AlertDialog(
            title: Text(busy
                ? '正在检查更新…'
                : error != null
                    ? '更新未完成'
                    : r == null
                        ? '已是最新版本'
                        : package != null
                            ? '安装包已校验'
                            : downloading
                                ? '正在下载更新'
                                : '发现新版本'),
            content: SizedBox(
                width: 360,
                child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                          '当前版本  ${widget.version}  ·  ${widget.build.split(' ').first}'),
                      const SizedBox(height: 12),
                      if (r != null)
                        Text(
                            'Windows x64  ·  ${r.version}  ·  ${r.date}  ·  ${(r.size / 1048576).toStringAsFixed(1)} MB'),
                      if (busy || downloading) ...[
                        const SizedBox(height: 12),
                        LinearProgressIndicator(value: busy ? null : progress)
                      ],
                      if (downloading) Text('${(progress * 100).floor()}%'),
                      if (package != null)
                        const Text(
                            'SHA-256 校验通过。请先结束远控，启动安装向导后退出 DeskKite。安装目录默认沿用当前位置。'),
                      if (error != null)
                        Text(error!,
                            style: TextStyle(
                                color: Theme.of(context).colorScheme.error)),
                      if (!busy && r == null && error == null)
                        const Text('目前没有更新的 DeskKite Windows 正式版。'),
                    ])),
            actions: [
              if (!busy && !downloading)
                TextButton(
                    onPressed: () => launchUrlString(deskKiteReleases),
                    child: const Text('查看发布记录')),
              TextButton(
                  onPressed: opening ? null : () => Navigator.pop(context),
                  child: Text(busy || downloading
                      ? '取消'
                      : r != null
                          ? '稍后'
                          : '关闭')),
              if (!busy && !downloading && (r != null || error != null))
                FilledButton(
                    onPressed: opening
                        ? null
                        : package != null
                            ? _install
                            : r != null
                                ? _download
                                : _check,
                    child: Text(package != null
                        ? '启动安装'
                        : error != null
                            ? '重试'
                            : '下载更新')),
            ]));
  }
}
