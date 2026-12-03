import 'package:flutter_hbb/desktop/widgets/deskkite_windows_session_style.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/desktop/widgets/deskkite_control_menu.dart';
import 'package:flutter_test/flutter_test.dart';

const _displays = ValueKey('displays');
const _cycle = ValueKey('cycle');
const _quality = ValueKey('quality');
const _exit = ValueKey('exit');
const _selected = ValueKey('selected');
const _plain = ValueKey('plain');
const _advanced = ValueKey('advanced');
const _leaf = ValueKey('leaf');

Future<void> openMenu(
  WidgetTester tester,
  double width,
  List<String> actions,
) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = Size(width, 600);
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Align(
          alignment: Alignment.topRight,
          child: Padding(
            padding: const EdgeInsets.all(8),
            child: DeskKiteControlMenu(
              menuChildren: [
                DeskKiteMenuBranch(
                  key: _displays,
                  icon: const Icon(Icons.monitor_outlined),
                  child: const Text('显示屏 2'),
                  menuChildren: [
                    DeskKiteMenuAction(
                      key: _selected,
                      checked: true,
                      closeOnActivate: false,
                      onPressed: () => actions.add('keep'),
                      child: const Text('本屏'),
                    ),
                    DeskKiteMenuAction(
                      key: _plain,
                      checked: false,
                      onPressed: () => actions.add('switch'),
                      child: const Text('第二屏'),
                    ),
                    DeskKiteMenuBranch(
                      key: _advanced,
                      menuChildren: [
                        DeskKiteMenuAction(
                          key: _leaf,
                          onPressed: () => actions.add('leaf'),
                          child: const Text('默认'),
                        ),
                      ],
                      child: const Text('分辨率'),
                    ),
                  ],
                ),
                DeskKiteMenuAction(
                  key: _cycle,
                  icon: const Icon(Icons.screen_share_outlined),
                  trailing: const Text('⌥⌘N'),
                  onPressed: () => actions.add('cycle'),
                  child: const Text('切换屏幕'),
                ),
                const DeskKiteMenuDivider(),
                DeskKiteMenuBranch(
                  key: _quality,
                  menuChildren: [
                    DeskKiteMenuAction(
                      onPressed: () {},
                      child: const Text('15M'),
                    ),
                  ],
                  child: const Text('画质'),
                ),
                DeskKiteMenuAction(
                  key: _exit,
                  foreground: Colors.red,
                  onPressed: () => actions.add('exit'),
                  child: const Text('退出远控'),
                ),
              ],
            ),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('控制中心'));
  await tester.pumpAndSettle();
}

// Use the painted text box: Expanded may give a much wider layout box than the actual label.
Rect labelBounds(WidgetTester tester, String text) {
  final paragraph = tester.renderObject<RenderParagraph>(find.text(text));
  final boxes = paragraph.getBoxesForSelection(
    TextSelection(baseOffset: 0, extentOffset: text.length),
  );
  return boxes
      .map((b) => b.toRect())
      .reduce((a, b) => a.expandToInclude(b))
      .shift(paragraph.localToGlobal(Offset.zero));
}

Rect checkRow(WidgetTester tester, Key key, String text, double width) {
  final rect = tester.getRect(find.byKey(key));
  expect(rect.height, closeTo(32, .1), reason: text);
  expect(rect.left, greaterThanOrEqualTo(0), reason: text);
  expect(rect.right, lessThanOrEqualTo(width), reason: text);
  expect(
    labelBounds(tester, text).left - rect.left,
    closeTo(38, .5),
    reason: text,
  );
  expect(
    tester.getCenter(find.text(text)).dy,
    closeTo(rect.center.dy, .6),
    reason: text,
  );
  return rect;
}

void expectLeadingIcon(WidgetTester tester, Key row, Finder icon) {
  final rect = tester.getRect(find.byKey(row));
  final center = tester.getCenter(icon);
  expect(center.dx - rect.left, closeTo(20, .5));
  expect(center.dy, closeTo(rect.center.dy, .5));
}

void main() {
  testWidgets(
    'Windows command opens and closes the menu with a Fluent glyph and focus border',
    (tester) async {
      await openMenu(tester, 600, []);
      final command = find.ancestor(
        of: find.byIcon(DeskKiteWindowsSessionStyle.controls),
        matching: find.byType(TextButton),
      );
      final style = tester.widget<TextButton>(command).style!;
      expect(tester.getSize(command).height, 32);
      expect(
        style.overlayColor!.resolve({WidgetState.hovered}),
        isNot(Colors.transparent),
      );
      expect(
        style.overlayColor!.resolve({WidgetState.pressed}),
        isNot(style.overlayColor!.resolve({WidgetState.hovered})),
      );
      expect(
        style.side!.resolve({WidgetState.focused})!.color,
        isNot(Colors.transparent),
      );
      expect(
        style.textStyle!.resolve({})!.fontFamily,
        DeskKiteWindowsSessionStyle.font,
      );
      await tester.tap(find.text('退出远控'));
      await tester.pumpAndSettle();
      expect(find.text('退出远控'), findsNothing);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.windows),
  );

  for (final width in [240.0, 500.0, 780.0, 1200.0]) {
    testWidgets('control menu rows and nested actions work at width $width', (
      tester,
    ) async {
      final actions = <String>[];
      await openMenu(tester, width, actions);
      final root = checkRow(tester, _displays, '显示屏 2', width);
      expect(root.width, width < 280 ? width - 32 : 248);
      for (final entry in [
        (_cycle, '切换屏幕'),
        (_quality, '画质'),
        (_exit, '退出远控'),
      ]) {
        final row = checkRow(tester, entry.$1, entry.$2, width);
        expect(row.left, root.left);
        expect(row.right, root.right);
      }
      expectLeadingIcon(tester, _displays, find.byIcon(Icons.monitor_outlined));
      expectLeadingIcon(
        tester,
        _cycle,
        find.byIcon(Icons.screen_share_outlined),
      );
      expect(find.byIcon(Icons.arrow_right), findsNothing);
      final arrows = find.byIcon(Icons.chevron_right);
      expect(arrows, findsNWidgets(2));
      expect(tester.getCenter(arrows.first).dy, closeTo(root.center.dy, .5));
      expect(
        tester.getCenter(arrows.first).dx,
        greaterThan(labelBounds(tester, '显示屏 2').right),
      );
      expect(
        tester.getCenter(find.text('⌥⌘N')).dy,
        closeTo(tester.getRect(find.byKey(_cycle)).center.dy, .5),
      );

      await tester.tap(find.text('显示屏 2'));
      await tester.pumpAndSettle();
      final selected = checkRow(tester, _selected, '本屏', width);
      checkRow(tester, _plain, '第二屏', width);
      final nested = checkRow(tester, _advanced, '分辨率', width);
      if (width >= 600) {
        expect(selected.right, lessThanOrEqualTo(root.left + 1));
      }
      final check = find.descendant(
        of: find.byKey(_selected),
        matching: find.byType(Icon),
      );
      expect(check, findsOneWidget);
      expect(find.byIcon(Icons.check_rounded), findsOneWidget);
      expectLeadingIcon(tester, _selected, check);
      await tester.tap(find.text('本屏'));
      await tester.pumpAndSettle();
      expect(actions, ['keep']);
      expect(find.text('分辨率'), findsOneWidget);
      await tester.tap(find.text('分辨率'));
      await tester.pumpAndSettle();
      final leaf = checkRow(tester, _leaf, '默认', width);
      if (width >= 900) {
        expect(leaf.right, lessThanOrEqualTo(nested.left + 1));
      } else if (width == 780) {
        expect(leaf.left, greaterThanOrEqualTo(nested.right - 1));
      }
      await tester.tap(find.text('默认'));
      await tester.pumpAndSettle();
      expect(actions, ['keep', 'leaf']);
      expect(find.text('显示屏 2'), findsNothing);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('keyboard can open a branch and invoke an action', (
    tester,
  ) async {
    final actions = <String>[];
    await openMenu(tester, 1000, actions);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    expect(find.text('本屏'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(actions, ['keep']);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('本屏'), findsNothing);
    expect(tester.takeException(), isNull);
  });
}
