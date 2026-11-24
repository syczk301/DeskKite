import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import '../lib/desktop/widgets/desklink_shell.dart';

void main() {
  testWidgets('DeskLink navigation and identity remain usable at minimum size',
      (tester) async {
    tester.view.physicalSize = const Size(800, 600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    var selected = '';
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: DeskLinkShell(
      identity: const Text('本机 ID'),
      content: const Center(child: Text('连接你的设备')),
      recent: false,
      onRemote: () => selected = 'remote',
      onRecent: () => selected = 'recent',
      onSettings: () => selected = 'settings',
      remoteLabel: '远程控制',
      recentLabel: '最近连接',
      settingsLabel: '设置',
    ))));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.text('本机 ID'), findsOneWidget);
    await tester.tap(find.text('最近连接'));
    expect(selected, 'recent');
    await tester.tap(find.text('设置'));
    expect(selected, 'settings');
    await tester.tap(find.text('远程控制'));
    expect(selected, 'remote');
  });
}
