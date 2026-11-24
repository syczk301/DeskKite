import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import '../lib/desktop/widgets/deskkite_windows_keymap.dart';

void main() {
  testWidgets('Windows mapping saves choices and restores all defaults', (tester) async {
    final options = <String, String>{};
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: SizedBox(width: 470,
      child: DeskKiteWindowsKeymap(read: (key) => options[key] ?? '',
        write: (key, value) async { options[key] = value; }),
    ))));
    expect(tester.widget<DropdownButton<String>>(find.byKey(const ValueKey('command'))).value, 'ctrl');
    await tester.tap(find.byKey(const ValueKey('command')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Alt').last);
    await tester.pumpAndSettle();
    expect(options['deskkite-win-key-command'], 'alt');
    await tester.tap(find.text('还原默认按键映射'));
    await tester.pumpAndSettle();
    expect(options, {
      'deskkite-win-key-command': 'ctrl', 'deskkite-win-key-option': 'alt',
      'deskkite-win-key-control': 'win', 'deskkite-win-key-delete': 'backspace',
      'deskkite-win-key-forward-delete': 'delete',
    });
    expect(tester.takeException(), isNull);
  });
}
