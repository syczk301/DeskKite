import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;
import 'package:flutter/material.dart';
import 'package:path_provider/path_provider.dart';

// Remote session windows and the device hub run in different Flutter engines.
class DeskKiteWallpaper {
  static const devicesKey = 'personal-devices-v1';
  static const accountKey = 'deskkite-account-v1';

  // The session window runs in a separate engine from the synced device list.
  static bool eligible(String id, String manual, String account) {
    if (saved(id, manual)) return true;
    if (id.isEmpty || utf8.encode(id).length > 96 || account.isEmpty) return false;
    try {
      final session = jsonDecode(account);
      return session is Map &&
          session['token'] is String && (session['token'] as String).isNotEmpty &&
          session['wallpaperPeers'] is List &&
          (session['wallpaperPeers'] as List).contains(id);
    } catch (_) {
      return false;
    }
  }

  static const maxBytes = 256 * 1024;

  static bool saved(String id, String list) {
    if (id.isEmpty || utf8.encode(id).length > 96) return false;
    try {
      final devices = jsonDecode(list);
      return devices is List && devices.any((e) => e is Map && e['id'] == id);
    } catch (_) {
      return false;
    }
  }

  static String fileName(String id) {
    final bytes = utf8.encode(id);
    if (bytes.isEmpty || bytes.length > 96) throw const FormatException();
    return '${bytes.map((v) => v.toRadixString(16).padLeft(2, '0')).join()}.jpg';
  }

  static Future<File> file(String id) async {
    final name = fileName(id);
    final root = await getApplicationCacheDirectory();
    return File('${root.path}/DeskKite/Wallpapers/$name');
  }

  static Future<void> store(String id, String encoded) async {
    if (encoded.length > 350000) return;
    File? tmp;
    try {
      final data = base64Decode(encoded);
      if (data.length > maxBytes ||
          data.length < 4 ||
          data[0] != 255 ||
          data[1] != 216) return;
      final buffer = await ui.ImmutableBuffer.fromUint8List(data);
      try {
        final image = await ui.ImageDescriptor.encoded(buffer);
        try {
          if (image.width != 1200 || image.height != 480) return;
          final codec = await image.instantiateCodec(targetWidth: 120);
          try {
            (await codec.getNextFrame()).image.dispose();
          } finally {
            codec.dispose();
          }
        } finally {
          image.dispose();
        }
      } finally {
        buffer.dispose();
      }
      final target = await file(id);
      await target.parent.create(recursive: true);
      tmp = File(
          '${target.path}.$pid.${DateTime.now().microsecondsSinceEpoch}.tmp');
      await tmp.writeAsBytes(data, flush: true);
      await tmp.rename(target.path);
      tmp = null;
    } catch (_) {
      // A failed refresh must not discard the last valid wallpaper.
      try {
        await tmp?.delete();
      } catch (_) {}
    }
  }

  static Future<void> forget(String id) async {
    try {
      await (await file(id)).delete();
    } catch (_) {}
  }
}

class DeviceWallpaper extends StatefulWidget {
  const DeviceWallpaper({super.key, required this.id});
  final String id;
  @override
  State<DeviceWallpaper> createState() => _DeviceWallpaperState();
}

class _DeviceWallpaperState extends State<DeviceWallpaper> {
  Uint8List? data;
  Timer? poll;
  DateTime? modified;
  bool reading = false;
  @override
  void initState() {
    super.initState();
    read();
    poll = Timer.periodic(const Duration(seconds: 3), (_) => read());
  }

  @override
  void dispose() {
    poll?.cancel();
    super.dispose();
  }

  Future<void> read() async {
    if (reading || widget.id.isEmpty) return;
    reading = true;
    try {
      final file = await DeskKiteWallpaper.file(widget.id);
      final stat = await file.stat();
      if (stat.type != FileSystemEntityType.file ||
          stat.size <= 0 ||
          stat.size > DeskKiteWallpaper.maxBytes ||
          stat.modified == modified) return;
      final bytes = await file.readAsBytes();
      if (!mounted) return;
      setState(() {
        modified = stat.modified;
        data = bytes;
      });
    } catch (_) {
      // The bundled artwork also covers offline first use and unavailable storage.
    } finally {
      reading = false;
    }
  }

  Widget fallback() => Image.asset('assets/device-hub-background.png',
      fit: BoxFit.cover, excludeFromSemantics: true);

  @override
  Widget build(BuildContext context) {
    if (data == null) return fallback();
    return Stack(fit: StackFit.expand, children: [
      ImageFiltered(
          imageFilter: ui.ImageFilter.blur(
              sigmaX: 2.6, sigmaY: 2.6, tileMode: ui.TileMode.clamp),
          child: Image.memory(data!,
              fit: BoxFit.cover,
              gaplessPlayback: true,
              excludeFromSemantics: true,
              errorBuilder: (_, __, ___) => fallback())),
      const DecoratedBox(
          decoration: BoxDecoration(
              gradient: LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  stops: [
            0,
            .58,
            1
          ],
                  colors: [
            Color(0x08000000),
            Color(0x07000000),
            Color(0x87000000)
          ]))),
    ]);
  }
}
