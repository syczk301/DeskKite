import 'dart:convert';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_hbb/desktop/widgets/personal_devices_workspace.dart';

void main() {
  test('personal device names and IDs survive local storage round trips', () {
    const devices = [PersonalDevice(id: '123456789', name: '我的 Mac mini')];
    final restored = PersonalDevice.decode(
        jsonEncode(devices.map((e) => e.toJson()).toList()));
    expect(restored.single.id, '123456789');
    expect(restored.single.name, '我的 Mac mini');
    expect(PersonalDevice.decode(''), isEmpty);
  });
  test('malformed stored data fails rather than silently replacing the list',
      () {
    expect(() => PersonalDevice.decode('{invalid'), throwsFormatException);
    expect(() => PersonalDevice.decode('[{"name":"Mac"}]'),
        throwsA(isA<TypeError>()));
  });
}
