import 'dart:convert';

/// A periodic native sample replaces the preceding sample for every screen.
/// Sparse events (e.g. an RTT update) only update the fields they carry.
class DeskKiteLinkTelemetry {
  Map<String, dynamic> _fps = {};
  Map<String, dynamic> _local = {};
  Map<String, dynamic> _host = {};
  String? bandwidth;
  String? routeLocalIp, routePeerIp, probeLoss;
  bool hasWebRtcRoute = false;

  void update(Map<String, dynamic> event) {
    final speed = event['speed'];
    if (speed is String && speed.isNotEmpty) {
      // The native "kB/s" counter divides received bytes/s by 1024.
      final kib = speed.endsWith('kB/s')
          ? double.tryParse(speed.substring(0, speed.length - 4))
          : null;
      final kbps = kib == null ? null : kib * 8.192;
      bandwidth = kbps == null || !kbps.isFinite || kbps < 0
          ? null
          : kbps >= 1000
              ? '${(kbps / 1000).toStringAsFixed(1)} Mbps'
              : '${kbps.toStringAsFixed(1)} Kbps';
      _fps = _snapshot(event['fps']) ?? {};
      final route = _snapshot(event['route_diagnostics']);
      hasWebRtcRoute = route != null;
      routeLocalIp = route?['local'] as String?;
      routePeerIp = route?['remote'] as String?;
      final loss = route?['loss_tenths'];
      probeLoss = loss is int && loss >= 0 && loss <= 1000
          ? '${(loss / 10).toStringAsFixed(1)}%（往返探测）'
          : null;
    }
    _local = _snapshot(event['display_diagnostics']) ?? _local;
    _host = _snapshot(event['host_display_diagnostics']) ?? _host;
  }

  static Map<String, dynamic>? _snapshot(dynamic encoded) {
    if (encoded is! String || encoded.isEmpty) return null;
    try {
      final decoded = jsonDecode(encoded);
      return decoded is Map<String, dynamic> ? decoded : null;
    } on FormatException {
      return null;
    }
  }

  String? _screenValue(int display, String? Function(String) value) {
    if (display >= 0) return value('$display');
    final ids = {..._fps.keys, ..._local.keys, ..._host.keys}
        .map(int.tryParse).whereType<int>().where((id) => id >= 0).toList()..sort();
    final values = {for (final id in ids) id: value('$id')};
    if (values.values.every((v) => v == null)) return null;
    if (values.values.toSet().length == 1) return values.values.first;
    return values.entries.map((e) => '屏 ${e.key + 1} · ${e.value ?? "未上报"}').join('\n');
  }

  String? fps(int display) => _screenValue(display, (id) {
    final rate = _fps[id];
    return rate is num && rate >= 0 ? '$rate' : null;
  });

  String? frameDelay(int display) => _screenValue(display, (id) {
    final local = _local[id];
    final ms = local is Map ? local['decode_ms'] : null;
    return ms is num && ms >= 0 ? '$ms ms（接收至解码）' : null;
  });

  String? capture(int display) => _screenValue(display, (id) {
    final host = _host[id];
    final name = host is Map ? host['capture'] : null;
    return name is String && name.isNotEmpty ? name : null;
  });

  String? codecImplementation(int display) => _screenValue(display, (id) {
    final local = _local[id];
    final host = _host[id];
    final encoder = const {'hardware': '硬编', 'software': '软编'}[
        host is Map ? host['encoder'] : null];
    final decoder = const {'hardware': '硬解', 'software': '软解'}[
        local is Map ? local['decoder'] : null];
    if (encoder == null && decoder == null) return null;
    return '${encoder ?? "编码未上报"} / ${decoder ?? "解码未上报"}';
  });
}
