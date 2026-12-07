import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter/material.dart';
import '../../models/platform_model.dart';
import 'deskkite_design.dart';
import 'deskkite_wallpaper.dart';

const _host = '121.40.53.169';
const _certificate =
    'MIIEIjCCAoqgAwIBAgIUYvgSB2biunTjH0ajt6ZOsnvqAqYwDQYJKoZIhvcNAQELBQAwGDEWMBQGA1UEAwwNMTIxLjQwLjUzLjE2OTAeFw0yNjEyMDcxNDMwMDZaFw0yOTEyMDYxNDMwMDZaMBgxFjAUBgNVBAMMDTEyMS40MC41My4xNjkwggGiMA0GCSqGSIb3DQEBAQUAA4IBjwAwggGKAoIBgQDCFxLUY9pB0IdVxwvH1wt6L0FaDNfmJlNifIjn9fn5ksLS1yGBIyTTtNafe+8L8BmZxIM+4550Sv0b9U5QmzcAeax49UqIMjH/79BBFZ2/ciw7H80zSMWNFVOs2JVhXlUEvvvhobx4dJRbSDQ4xFkLAoFgq6HCEGi5WppJM9R7cugszEEWPMe9IEEBoY8b1rNk9juAGJ5JahXA2TN1umeoWFpeIuSPnd/CWmCjDm7NaUnsAuGfk7alMxjXXfectN0AiuMFMcJ6lZgMkwegbsINu1grko8uUV7CfX3jsP1r5kXUpo68b6FiNX2pZZDk5GgV6iiTjq8Nj+J7AK9+hux6/VUflR8si6gzmGClnYJEOLiaKhvfr2SKpUTXlO6vV3tomVTo+uoR3agM35s97KUv+wmKxGM84cIPpk0U6+WlRC7DtAochOp7WvhfwQrLIYmhoUU57DCBRtptWZBtLuPVqzx1iDo9TgtiazN1GuaMtA45082tenGTfp3G9tNwCP0CAwEAAaNkMGIwHQYDVR0OBBYEFB+eOJYbsW0zmYKS+cauGm8LH8JyMB8GA1UdIwQYMBaAFB+eOJYbsW0zmYKS+cauGm8LH8JyMA8GA1UdEwEB/wQFMAMBAf8wDwYDVR0RBAgwBocEeSg1qTANBgkqhkiG9w0BAQsFAAOCAYEAuw62+Z7g+HhSujAJkuob+A/cT42FCiODkorSbOGtOFuFmR/ItQkicDmwDcCdF1a2f8pgjeSvtf19a6ZcBdj0H02C8P/I/4sDAeHbVfLwEvE9Kys/t3idCyEc3XSKcMTyTvzAjobrNk8lL8JJ8TnzPEknCe/PcjEIF/I2cNw7Ax5XGLG94BZlfJNZdiCANC1oLSR5gxntoxUllBQjspbRGHZYWL/sZ5yL7cmDorSfeT1CCNL2DkFTu8JGZ4a2B1MZxRc4E+52qVztVSN+QcYEVIxtsTNabS3B8EHOauOfu4ln7iZRVanVcriRW26va3Bi4YOiKmC55WMfOmDSbHw+GvMS0oLQsAgxdUglXC5BxHIwuwTgQYaesPKMn0A+4LvAv4B+sSigGwvkZaEWWGDFQzenr9WwyArP0JRkdVbSAU5WVvxH9mm1OMNfuX8Sskm7sJ+Y6ez6kh7beXDx7iqnS9PIdvOsPDi0aR8pDe6yQqp/uSwvHy5jiYNrXnAfQZBw';
const _options = {
  'key': 'bwtQR814LHnmy2gpQoJRQQrSH9LYbINDhmaBgoZgmG4=',
  'relay-server': '$_host:21117',
  'custom-rendezvous-server': _host,
};

class DeskKiteAccount extends ChangeNotifier {
  static final instance = DeskKiteAccount();
  static const _sessionKey = DeskKiteWallpaper.accountKey;
  static const _deviceKey = 'deskkite-installation-v1';
  String user = '', _token = '', _device = '', error = '', localId = '';
  bool busy = false;
  List<Map<String, dynamic>> peers = [];
  Timer? _timer;
  bool get signedIn => _token.isNotEmpty;

  Future<Map<String, dynamic>> _post(
      String action, Map<String, String> body) async {
    final client = HttpClient(context: SecurityContext(withTrustedRoots: false))
      ..connectionTimeout = const Duration(seconds: 6)
      ..badCertificateCallback = (cert, host, port) =>
          host == _host &&
          port == 443 &&
          base64Encode(cert.der) == _certificate &&
          DateTime.now().isBefore(cert.endValidity) &&
          DateTime.now().isAfter(cert.startValidity);
    try {
      final req = await client.postUrl(Uri.https(_host, '/v1/$action'));
      req.followRedirects = false;
      req.headers.contentType = ContentType.json;
      if (signedIn)
        req.headers.set(HttpHeaders.authorizationHeader, 'Bearer $_token');
      req.add(utf8.encode(jsonEncode(body)));
      final resp = await req.close().timeout(const Duration(seconds: 10));
      if (resp.statusCode == 429) throw '尝试过于频繁，请稍后重试';
      if (resp.statusCode == 401) {
        await _clear();
        throw '登录已失效，请重新登录';
      }
      final result = jsonDecode(await utf8.decoder
          .bind(resp)
          .join()
          .timeout(const Duration(seconds: 6))) as Map<String, dynamic>;
      if (resp.statusCode != 200) throw result['error'] ?? '服务暂不可用';
      return result;
    } finally {
      client.close(force: true);
    }
  }

  Future<void> _connect() async {
    for (final entry in _options.entries) {
      if (await bind.mainGetOption(key: entry.key) == entry.value) continue;
      if (bind.mainIsOptionFixed(key: entry.key)) throw '网络设置已由管理员固定';
      await bind.mainSetOption(key: entry.key, value: entry.value);
      if (await bind.mainGetOption(key: entry.key) != entry.value)
        throw '服务器设置未生效，请检查网络设置';
    }
  }

  Future<void> start() async {
    if (_timer != null || busy) return;
    if (!Platform.isMacOS && !Platform.isWindows) return;
    try {
      final raw = bind.mainGetLocalOption(key: _sessionKey);
      _device = bind.mainGetLocalOption(key: _deviceKey);
      if (raw.isNotEmpty) {
        final saved = jsonDecode(raw);
        _heartbeat();
        user = saved['user'];
        _token = saved['token'];
      } else if (Platform.isWindows || Platform.isMacOS) {
        final env = Platform.environment;
        final folder = Platform.isWindows
            ? "${env['APPDATA']}/DeskKite"
            : "${env['HOME']}/Library/Application Support/DeskKite";
        final seed = File('$folder/account-setup.json');
        if (!await seed.exists()) return;
        final saved = jsonDecode(await seed.readAsString());
        if (saved['id'] != await bind.mainGetMyId()) throw '设备 ID 已变更，请重新登录';
        await _connect();
        _device = saved['device'];
        await bind.mainSetLocalOption(key: _deviceKey, value: _device);
        await _save(saved);
        await seed.delete();
      }
      await refresh();
    } catch (e) {
      error = e is String ? e : '账号初始化失败，请重新登录';
      notifyListeners();
    }
  }

  Future<void> _shareWallpaperPeers() async {
    final ids = peers.map((p) => p['id'] as String).toSet().toList()..sort();
    final raw = bind.mainGetLocalOption(key: _sessionKey);
    if (!signedIn || raw.isEmpty) return;
    final session = jsonDecode(raw) as Map<String, dynamic>;
    if (session['token'] != _token) return;
    if (jsonEncode(session['wallpaperPeers']) == jsonEncode(ids)) return;
    session['wallpaperPeers'] = ids;
    await bind.mainSetLocalOption(key: _sessionKey, value: jsonEncode(session));
  }

  Future<void> _save(Map data) async {
    final raw = jsonEncode({'user': data['user'], 'token': data['token']});
    await bind.mainSetLocalOption(key: _sessionKey, value: raw);
    if (bind.mainGetLocalOption(key: _sessionKey) != raw) throw '无法保存登录状态';
    _heartbeat();
    user = data['user'];
    _token = data['token'];
  }

  void _heartbeat() {
    _timer ??= Timer.periodic(const Duration(seconds: 30), (_) => refresh());
  }

  Future<void> _clear() async {
    _timer?.cancel();
    _timer = null;
    _token = user = error = '';
    peers = [];
    await bind.mainSetLocalOption(key: _sessionKey, value: '');
    notifyListeners();
  }

  Future<void> refresh(
      {String action = 'sync', Map<String, String> fields = const {}}) async {
    if (busy || (action == 'sync' && !signedIn)) return;
    busy = true;
    try {
      if (action == 'logout') {
        await _post(action, {});
        await _clear();
        return;
      }
      if (_device.isEmpty) {
        final random = Random.secure();
        _device = List.generate(32,
                (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'))
            .join();
        await bind.mainSetLocalOption(key: _deviceKey, value: _device);
      }
      localId = await bind.mainGetMyId();
      if (localId.isEmpty) throw '本机 ID 尚未就绪，稍后重试';
      final info = jsonDecode(bind.mainGetLoginDeviceInfo());
      if (action != 'sync') {
        final host = await bind.mainGetOption(key: 'custom-rendezvous-server');
        if (host.isNotEmpty && host != _host) throw '请先在网络设置中切换至杭州服务器';
      }
      if (action == 'sync' &&
          await bind.mainGetOption(key: 'custom-rendezvous-server') != _host) {
        peers = [];
        await _shareWallpaperPeers();
        throw '服务器已切换，账号设备同步已暂停';
      }
      final result = await _post(action, {
        ...fields,
        'device': _device,
        'id': localId,
        'os': Platform.operatingSystem,
        'name': info['name'] ?? Platform.localHostname,
      });
      if (action != 'sync') {
        await _connect();
        await _save(result);
      }
      peers = (result['devices'] as List)
          .cast<Map<String, dynamic>>()
          .where((p) => p['id'] != localId)
          .toList();
      await _shareWallpaperPeers();
      error = '';
    } catch (e) {
      error = e is String ? e : '暂时无法同步，请检查网络后重试';
    } finally {
      busy = false;
      notifyListeners();
    }
  }
}

class DeskKiteAccountPanel extends StatelessWidget {
  const DeskKiteAccountPanel({super.key, this.restricted = false});
  final bool restricted;

  @override
  Widget build(BuildContext context) {
    final account = DeskKiteAccount.instance;
    return ListenableBuilder(
        listenable: account,
        builder: (context, _) => KitePanel(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
            child: Row(children: [
              Icon(
                  account.signedIn
                      ? Icons.cloud_done_outlined
                      : Icons.account_circle_outlined,
                  color: kiteBlue,
                  size: 24),
              const SizedBox(width: 12),
              Expanded(
                  child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                    Text(
                        account.signedIn
                            ? 'DeskKite · ${account.user}'
                            : '登录 DeskKite',
                        style: const TextStyle(
                            fontSize: 14, fontWeight: FontWeight.w600)),
                    const SizedBox(height: 4),
                    Text(
                        account.error.isNotEmpty
                            ? account.error
                            : account.signedIn
                                ? '已同步 ${account.peers.length} 台其他设备 · 手动添加的设备仅保存在本机'
                                : '使用同一账号登录，自动显示其他电脑。',
                        style: TextStyle(
                            fontSize: 12,
                            color: account.error.isEmpty
                                ? Theme.of(context).hintColor
                                : Theme.of(context).colorScheme.error)),
                  ])),
              if (!restricted && account.signedIn)
                IconButton(
                    tooltip: '同步设备',
                    onPressed: account.busy ? null : () => account.refresh(),
                    icon: const Icon(Icons.refresh, size: 19)),
              if (!restricted)
                TextButton(
                    onPressed: account.busy
                        ? null
                        : () async {
                            if (!account.signedIn) {
                              await showDialog<void>(
                                  context: context,
                                  barrierDismissible: false,
                                  builder: (_) => const _SignIn());
                              return;
                            }
                            final ok = await showDialog<bool>(
                                context: context,
                                builder: (c) => AlertDialog(
                                        title: const Text('退出当前账号？'),
                                        content: const Text(
                                            '这台电脑将从账号设备中移除。本机手动添加的设备会保留。'),
                                        actions: [
                                          TextButton(
                                              onPressed: () => Navigator.pop(c),
                                              child: const Text('取消')),
                                          FilledButton(
                                              onPressed: () =>
                                                  Navigator.pop(c, true),
                                              child: const Text('退出登录'))
                                        ]));
                            if (ok == true)
                              await account.refresh(action: 'logout');
                          },
                    child: Text(account.signedIn ? '退出登录' : '登录 / 注册')),
            ])));
  }
}

class _SignIn extends StatefulWidget {
  const _SignIn();
  @override
  State<_SignIn> createState() => _SignInState();
}

class _SignInState extends State<_SignIn> {
  bool register = false, waiting = false;
  String name = '', password = '', code = '', error = '';
  Future<void> submit() async {
    if (waiting) return;
    if (name.trim().isEmpty ||
        password.isEmpty ||
        (register && code.trim().isEmpty)) {
      setState(() => error = '请填写完整信息');
      return;
    }
    setState(() => waiting = true);
    final account = DeskKiteAccount.instance;
    await account.refresh(action: register ? 'register' : 'login', fields: {
      'user': name.trim(),
      'password': password,
      if (register) 'invite': code.trim()
    });
    if (!mounted) return;
    if (account.signedIn) {
      Navigator.pop(context);
      return;
    }
    setState(() {
      waiting = false;
      error = account.error;
    });
  }

  @override
  Widget build(BuildContext context) => PopScope(
      canPop: !waiting,
      child: AlertDialog(
          title: Text(register ? '创建 DeskKite 账号' : '登录 DeskKite'),
          content: SizedBox(
              width: 355,
              child: SingleChildScrollView(
                  child: Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                    const Text('使用杭州服务器同步本机名称、设备 ID 和系统类型。远控仍需单独验证。',
                        style: TextStyle(fontSize: 13, height: 1.5)),
                    const SizedBox(height: 18),
                    TextField(
                        autofocus: true,
                        enabled: !waiting,
                        onChanged: (v) => name = v,
                        decoration: const InputDecoration(
                            labelText: '账号', hintText: '3–32 位英文字母或数字')),
                    const SizedBox(height: 14),
                    TextField(
                        enabled: !waiting,
                        obscureText: true,
                        enableSuggestions: false,
                        autocorrect: false,
                        onChanged: (v) => password = v,
                        onSubmitted: (_) {
                          if (!register) submit();
                        },
                        decoration: const InputDecoration(
                            labelText: '密码', hintText: '至少 12 位')),
                    if (register) ...[
                      const SizedBox(height: 14),
                      TextField(
                          enabled: !waiting,
                          onChanged: (v) => code = v,
                          onSubmitted: (_) => submit(),
                          decoration:
                              const InputDecoration(labelText: '一次性邀请码'))
                    ],
                    if (error.isNotEmpty)
                      Padding(
                          padding: const EdgeInsets.only(top: 12),
                          child: Text(error,
                              style: TextStyle(
                                  color: Theme.of(context).colorScheme.error))),
                  ]))),
          actions: [
            TextButton(
                onPressed: waiting
                    ? null
                    : () => setState(() {
                          register = !register;
                          error = '';
                          code = '';
                        }),
                child: Text(register ? '已有账号' : '注册账号')),
            TextButton(
                onPressed: waiting ? null : () => Navigator.pop(context),
                child: const Text('取消')),
            FilledButton(
                onPressed: waiting ? null : submit,
                child: Text(waiting
                    ? '请稍候…'
                    : register
                        ? '注册并登录'
                        : '登录'))
          ]));
}
