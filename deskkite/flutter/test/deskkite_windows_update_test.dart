import 'dart:io';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_hbb/desktop/widgets/deskkite_windows_release.dart';

void main() {
  Map release(String v, String date,
          {bool preview = false, String digest = ''}) =>
      {
        'tag_name': 'v$v-$date',
        'draft': false,
        'prerelease': preview,
        'assets': [
          {
            'name': 'DeskKite-$v-$date-windows-x64-setup.exe',
            'state': 'uploaded',
            'size': 3,
            'digest': 'sha256:${digest.isEmpty ? 'a' * 64 : digest}'
          }
        ]
      };
  test('Windows only offers newer stable DeskKite installers', () {
    final r = WindowsRelease.parse([
      release('1.6.0', '20261210', preview: true),
      release('1.5.4', '20261203'),
      release('1.5.4', '20261208')
    ]);
    expect(r.newerThan('1.5.4', '2026-12-07 23:00'), isTrue);
    expect(r.newerThan('1.5.4', '2026-12-08 02:00'), isFalse);
    expect(r.newerThan('1.5.4', '2026-12-09 08:00'), isFalse);
    expect(r.newerThan('1.5.10', '2026-11-01'), isFalse);
    expect(r.uri.toString(),
        'https://github.com/syczk301/DeskKite/releases/download/v1.5.4-20261208/DeskKite-1.5.4-20261208-windows-x64-setup.exe');
  });
  test('A missing or malformed digest blocks the download', () {
    expect(
        () =>
            WindowsRelease.parse([release('1.6.0', '20261209', digest: 'bad')]),
        throwsFormatException);
  });
  test('Modified installer of the same size is rejected', () async {
    final r = WindowsRelease.parse([
      release('1.6.0', '20261209',
          digest:
              'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad')
    ]);
    final dir = await Directory.systemTemp.createTemp('dk-check-');
    addTearDown(() => dir.delete(recursive: true));
    final file = File(dir.path + Platform.pathSeparator + r.name);
    await r.verify(await file.writeAsString('abc'));
    await expectLater(
        r.verify(await file.writeAsString('abd')), throwsFormatException);
  });
}
