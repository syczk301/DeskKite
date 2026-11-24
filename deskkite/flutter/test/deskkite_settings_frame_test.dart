import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import '../lib/desktop/widgets/deskkite_design.dart';

void main() {
  testWidgets('settings categories remain reachable at minimum desktop size', (tester) async {
    tester.view.physicalSize = const Size(800, 600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    var selected = 0;
    await tester.pumpWidget(MaterialApp(theme: deskKiteTheme(ThemeData.light()),
      home: Scaffold(body: StatefulBuilder(builder: (context, setState) => KiteSettingsFrame(
        labels: const ['常规', '安全', '网络', '显示', '账户', '关于'],
        icons: const [Icons.settings, Icons.lock, Icons.link, Icons.monitor, Icons.person, Icons.info],
        selected: selected, onSelected: (i) => setState(() => selected = i),
        child: ListView(children: [Text('页面 $selected')]),
      )))));
    await tester.pumpAndSettle();
    await tester.tap(find.text('关于'));
    await tester.pumpAndSettle();
    expect(find.text('页面 5'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
