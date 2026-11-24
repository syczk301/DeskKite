import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import '../lib/desktop/widgets/deskkite_control_menu.dart';

void main() {
  for (final width in [500.0, 1200.0]) {
    testWidgets('control menu remains aligned and usable at $width', (tester) async {
      tester.view.physicalSize = Size(width, 800);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      var invoked = false;
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: Align(
        alignment: Alignment.topRight,
        child: Padding(padding: const EdgeInsets.all(8), child: DeskKiteControlMenu(
          menuChildren: [
            SubmenuButton(leadingIcon: const Icon(Icons.desktop_windows_outlined),
              menuChildren: [MenuItemButton(onPressed: () => invoked = true,
                child: const Text('显示屏 2'))], child: const Text('显示屏 1')),
            MenuItemButton(onPressed: () {}, leadingIcon: const Icon(Icons.screen_share_outlined),
              child: const Text('切换下一个屏幕')),
            const Divider(),
            MenuItemButton(onPressed: () {}, leadingIcon: const Icon(Icons.logout),
              child: const Text('退出远控')),
          ],
        )),
      ))));
      await tester.tap(find.text('控制中心'));
      await tester.pumpAndSettle();
      expect(find.byIcon(Icons.chevron_right), findsOneWidget);
      expect(find.byIcon(Icons.arrow_right), findsNothing);
      final itemContext = tester.element(find.byType(SubmenuButton));
      expect(MenuButtonTheme.of(itemContext).style!.foregroundColor!.resolve({}),
        const Color(0xFF25282D));
      final first = tester.getRect(find.byType(SubmenuButton));
      final next = tester.getRect(find.widgetWithText(MenuItemButton, '切换下一个屏幕'));
      expect(first.width, 248);
      expect(first.left, next.left);
      expect(first.height, next.height);
      expect(first.right, lessThanOrEqualTo(width - 8));
      expect(first.left, greaterThanOrEqualTo(0));
      await tester.tap(find.text('显示屏 1'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('显示屏 2'));
      await tester.pumpAndSettle();
      expect(invoked, isTrue);
      expect(tester.takeException(), isNull);
    });
  }
}
