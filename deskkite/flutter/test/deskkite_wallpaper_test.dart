import 'dart:convert';
import 'dart:io';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_hbb/desktop/widgets/deskkite_wallpaper.dart';
import 'package:image/image.dart' as img;
import 'package:path_provider_platform_interface/path_provider_platform_interface.dart';

class _Cache extends PathProviderPlatform {
  _Cache(this.root);
  final Directory root;
  @override
  Future<String?> getApplicationCachePath() async => root.path;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('only saved IDs match, with distinct safe cache names', () {
    const list = '[{"id":"a/../b"}]';
    expect(DeskKiteWallpaper.saved('a/../b', list), isTrue);
    expect(DeskKiteWallpaper.saved('b', list), isFalse);
    expect(DeskKiteWallpaper.saved('b', 'invalid'), isFalse);
    expect(DeskKiteWallpaper.fileName('a/../b'), isNot(contains('/')));
    expect(DeskKiteWallpaper.fileName('Mac'),
        isNot(DeskKiteWallpaper.fileName('mac')));
  });
  test('synced IDs qualify without a manual entry only in their active session', () {
    const account = '{"token":"test","wallpaperPeers":["123456"]}';
    expect(DeskKiteWallpaper.eligible('123456', '', account), isTrue);
    expect(DeskKiteWallpaper.eligible('123', '[]', account), isFalse);
    expect(DeskKiteWallpaper.eligible('123456', '[]', ''), isFalse);
    expect(DeskKiteWallpaper.eligible('123456', '', '{"wallpaperPeers":["123456"]}'), isFalse);
    expect(DeskKiteWallpaper.eligible('ip', '[{"id":"ip"}]', 'broken'), isTrue);
  });
  test(
      'updates one wallpaper, survives malformed replies and clears on removal',
      () async {
    final old = PathProviderPlatform.instance;
    final tmp = await Directory.systemTemp.createTemp('kite-cover-');
    PathProviderPlatform.instance = _Cache(tmp);
    addTearDown(() async {
      PathProviderPlatform.instance = old;
      await tmp.delete(recursive: true);
    });
    final image = img.Image(width: 1200, height: 480);
    final first = img.encodeJpg(image);
    await DeskKiteWallpaper.store('A', base64Encode(first));
    final a = await DeskKiteWallpaper.file('A');
    expect(await a.readAsBytes(), first);
    expect(await (await DeskKiteWallpaper.file('B')).exists(), isFalse);
    await DeskKiteWallpaper.store('A', 'not-jpeg');
    await DeskKiteWallpaper.store(
        'A', base64Encode(img.encodeJpg(img.Image(width: 100, height: 60))));
    expect(await a.readAsBytes(), first);
    img.fill(image, color: img.ColorRgb8(255, 20, 80));
    final second = img.encodeJpg(image);
    await DeskKiteWallpaper.store('A', base64Encode(second));
    expect(await a.readAsBytes(), second);
    await DeskKiteWallpaper.forget('A');
    expect(await a.exists(), isFalse);
  });
}
