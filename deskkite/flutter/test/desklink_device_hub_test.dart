import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';
import '../lib/desktop/widgets/desklink_device_hub.dart';

void main() {
  for (final width in [471.0, 800.0]) {
  testWidgets('device actions stay reachable at width $width',
      (tester) async {
    tester.view.physicalSize = Size(width, 600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    var action = '';
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: DeskLinkDeviceHub(
      title: '我的 MacBook Pro — 用于检查长设备名称',
      personalDevice: true,
      deviceId: '000000000',
      status: const SizedBox(height: 40),
      input: const TextField(),
      peers: const Text('No peers'),
      browseOnly: false,
      onConnect: () => action = 'connect',
      onWatch: () => action = 'watch',
      onFiles: () => action = 'files',
      onTerminal: () => action = 'terminal',
      onTunnel: () => action = 'tunnel',
    ))));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.text('进入桌面'), findsNothing);
    final cover = tester.getRect(find.byType(Image));
    final caption = find.text('点击画面进入桌面');
    final restY = tester.getCenter(caption).dy;
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(cover.center);
    await tester.pumpAndSettle();
    expect(tester.getCenter(caption).dy, closeTo(restY - 4, 0.1));
    await mouse.moveTo(Offset.zero);
    await tester.pumpAndSettle();
    expect(tester.getCenter(caption).dy, closeTo(restY, 0.1));
    await mouse.removePointer();
    for (final point in [cover.topLeft + const Offset(6, 6),
      cover.center, cover.bottomRight - const Offset(6, 6)]) {
      action = '';
      await tester.tapAt(point);
      expect(action, 'connect');
    }
    for (final entry in {
      '文件传输': 'files',
      '终端': 'terminal',
      '端口映射': 'tunnel',
      '观看模式': 'watch',
    }.entries) {
      await tester.ensureVisible(find.text(entry.key));
      await tester.tapAt(tester.getCenter(find.text(entry.key)));
      expect(action, entry.value);
    }
    expect(tester.takeException(), isNull);
  });
  }
}
