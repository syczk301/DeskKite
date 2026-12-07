import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:crypto/crypto.dart';

const _repo = 'syczk301/DeskKite';
const deskKiteReleases = 'https://github.com/$_repo/releases';

class WindowsRelease {
  final String version, date, digest, name;
  final int size;
  WindowsRelease(this.version, this.date, this.digest, this.name, this.size);

  Uri get uri => Uri.parse('$deskKiteReleases/download/v$version-$date/$name');

  bool newerThan(String local, String build) {
    final installed =
        RegExp(r'^v?(\d+\.\d+\.\d+)(?:\+\d+)?$').firstMatch(local.trim());
    if (installed == null) throw const FormatException('无法识别当前版本');
    final a = version.split('.'), b = installed[1]!.split('.');
    for (var i = 0; i < 3; i++) {
      final cmp = int.parse(a[i]).compareTo(int.parse(b[i]));
      if (cmp != 0) return cmp > 0;
    }
    final day = build.replaceAll('-', '');
    if (!RegExp(r'^\d{8}').hasMatch(day)) {
      throw const FormatException('无法识别构建日期');
    }
    return date.compareTo(day.substring(0, 8)) > 0;
  }

  static WindowsRelease parse(List releases) {
    WindowsRelease? best;
    for (final item in releases.whereType<Map>()) {
      if (item['draft'] != false || item['prerelease'] != false) continue;
      final tag = RegExp(r'^v(\d+\.\d+\.\d+)-(\d{8})$')
          .firstMatch(item['tag_name'].toString());
      if (tag == null || item['assets'] is! List) continue;
      final name = 'DeskKite-${tag[1]!}-${tag[2]!}-windows-x64-setup.exe';
      for (final asset in (item['assets'] as List).whereType<Map>()) {
        if (asset['name'] != name || asset['state'] != 'uploaded') continue;
        final hash = RegExp(r'^sha256:([a-f0-9]{64})$')
            .firstMatch(asset['digest'].toString());
        final size = asset['size'];
        if (hash == null ||
            size is! int ||
            size <= 0 ||
            size > 512 * 1024 * 1024) {
          throw const FormatException('安装包缺少有效校验信息');
        }
        final release = WindowsRelease(tag[1]!, tag[2]!, hash[1]!, name, size);
        if (best == null || release.newerThan(best.version, best.date)) {
          best = release;
        }
      }
    }
    if (best == null) throw const FormatException('暂未找到 Windows 正式版安装包');
    return best;
  }

  static Future<HttpClientResponse> _get(HttpClient client, Uri uri) async {
    for (int i = 0; i < 5; i++) {
      if (uri.scheme != 'https' ||
          uri.userInfo.isNotEmpty ||
          uri.port != 443 ||
          !const {
            'api.github.com',
            'github.com',
            'release-assets.githubusercontent.com',
            'objects.githubusercontent.com'
          }.contains(uri.host)) {
        throw const FormatException('下载地址不受信任');
      }
      final req = await client.getUrl(uri);
      req.followRedirects = false;
      final res = await req.close().timeout(const Duration(seconds: 15));
      if (res.statusCode == 200) return res;
      final next = res.headers.value(HttpHeaders.locationHeader);
      if (!res.isRedirect || next == null) {
        throw HttpException('HTTP ${res.statusCode}');
      }
      uri = uri.resolve(next);
      await res.drain<void>();
    }
    throw const HttpException('重定向次数过多');
  }

  static Future<WindowsRelease> latest() async {
    final client = HttpClient()
      ..userAgent = 'DeskKite-Windows'
      ..connectionTimeout = const Duration(seconds: 10);
    try {
      final res = await _get(
          client,
          Uri.https(
              'api.github.com', '/repos/$_repo/releases', {'per_page': '20'}));
      final body = await utf8.decoder
          .bind(res)
          .join()
          .timeout(const Duration(seconds: 15));
      return parse(jsonDecode(body) as List);
    } finally {
      client.close(force: true);
    }
  }

  Future<void> verify(File file) async {
    if (await file.length() != size ||
        (await sha256.bind(file.openRead()).first).toString() != digest) {
      throw const FormatException('安装包校验失败，已阻止安装');
    }
  }

  Future<File> download(
      HttpClient client, void Function(double) progress) async {
    final dir = await Directory.systemTemp.createTemp('DeskKite-update-');
    try {
      final file = File(dir.path + Platform.pathSeparator + name);
      final res = await _get(client, uri);
      var total = 0;
      final sink = file.openWrite();
      try {
        await sink
            .addStream(res.timeout(const Duration(seconds: 30)).map((bytes) {
          total += bytes.length;
          if (total > size) throw const FormatException('安装包大小异常');
          progress(total / size);
          return bytes;
        }));
      } finally {
        await sink.close();
      }
      await verify(file);
      return file;
    } catch (_) {
      await dir.delete(recursive: true);
      rethrow;
    } finally {
      client.close(force: true);
    }
  }
}
