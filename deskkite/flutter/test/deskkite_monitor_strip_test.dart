import 'package:flutter_hbb/desktop/widgets/deskkite_windows_session_style.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_hbb/desktop/widgets/deskkite_monitor_strip.dart';

Future<void> showStrip(
  WidgetTester tester, {
  required List<String> labels,
  required List<String> resolutions,
  required ValueChanged<int> record,
  double width = 560,
}) async {
  var selected = 0;
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Center(
          child: SizedBox(
            width: width,
            child: StatefulBuilder(
              builder: (context, update) => DeskKiteMonitorStrip(
                labels: labels,
                resolutions: resolutions,
                selected: selected,
                onSelected: (i) {
                  record(i);
                  update(() => selected = i);
                },
              ),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'offscreen selection follows connection and resize but leaves manual scroll alone',
    (tester) async {
      var width = 180.0;
      var selected = 1;
      late StateSetter update;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: StatefulBuilder(
                builder: (context, setState) {
                  update = setState;
                  return SizedBox(
                    width: width,
                    child: DeskKiteMonitorStrip(
                      labels: const ['显示屏 1', '显示屏 2', '显示屏 3'],
                      resolutions: const [
                        '1920×1080',
                        '2560×1440',
                        '3840×2160',
                      ],
                      selected: selected,
                      onSelected: (i) => update(() => selected = i),
                    ),
                  );
                },
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final scrollable = find.byType(SingleChildScrollView);
      double offset() =>
          tester.widget<SingleChildScrollView>(scrollable).controller!.offset;
      const tab = DeskKiteMonitorStrip.tabWidth;
      expect(offset(), tab);
      expect(find.text('显示屏 2').hitTestable(), findsOneWidget);
      await tester.drag(scrollable, const Offset(360, 0));
      await tester.pumpAndSettle();
      expect(offset(), 0);
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      addTearDown(mouse.removePointer);
      await mouse.addPointer(location: Offset.zero);
      await mouse.moveTo(tester.getCenter(find.text('显示屏 1')));
      await tester.pumpAndSettle();
      expect(offset(), 0);
      update(() => width = 360);
      await tester.pumpAndSettle();
      expect(offset(), 2 * tab - width);
      update(() => width = 200);
      await tester.pumpAndSettle();
      expect(offset(), tab);
      update(() => selected = 2);
      await tester.pumpAndSettle();
      expect(offset(), 2 * tab);
      expect(find.text('显示屏 3').hitTestable(), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  for (final width in [180.0, 560.0]) {
    testWidgets('display switching stays reachable at width $width', (
      tester,
    ) async {
      final selections = <int>[];
      const labels = ['显示屏 1 (JU24F160L)', '显示屏 2 (JU27F160L)', '显示屏 3'];
      await showStrip(
        tester,
        width: width,
        labels: labels,
        resolutions: ['3840 × 2160', '2560 × 1440', '1920 × 1080'],
        record: selections.add,
      );
      expect(find.text(labels[1]), findsOneWidget);
      await tester.ensureVisible(find.text(labels[2]));
      await tester.pumpAndSettle();
      await tester.tap(find.text(labels[2]));
      await tester.pumpAndSettle();
      expect(selections, [2]);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
    'monitor tabs meet the desktop and keep a stable center on hover or click',
    (tester) async {
      final selections = <int>[];
      await showStrip(
        tester,
        labels: ['显示屏 1', '显示屏 2'],
        resolutions: ['3840×2160', '2560×1440'],
        record: selections.add,
      );
      final strip = tester.getRect(find.byType(DeskKiteMonitorStrip));
      final clipFinder = find.descendant(
        of: find.byType(DeskKiteMonitorStrip),
        matching: find.byWidgetPredicate(
          (w) => w is ClipPath && w.child is AnimatedContainer,
        ),
      );
      final windows =
          Theme.of(
            tester.element(find.byType(DeskKiteMonitorStrip)),
          ).platform ==
          TargetPlatform.windows;
      final iconFinder = windows
          ? find.byIcon(DeskKiteWindowsSessionStyle.monitor)
          : find.byWidgetPredicate(
              (w) =>
                  w is Container &&
                  w.constraints?.maxWidth == 15 &&
                  w.constraints?.maxHeight == 11,
            );
      expect(iconFinder, findsNWidgets(2));
      expect(clipFinder, windows ? findsNothing : findsNWidgets(2));
      final tabContents = [
        iconFinder.at(0),
        find.text('显示屏 1'),
        find.text('3840×2160'),
        iconFinder.at(1),
        find.text('显示屏 2'),
        find.text('2560×1440'),
      ];
      final centers = tabContents.map(tester.getCenter).toList();
      void expectAligned() {
        expect(strip.height, 40);
        for (var i = 0; i < tabContents.length; i++) {
          final center = tester.getCenter(tabContents[i]);
          expect(center.dy, closeTo(strip.top + 20, 0.5));
          expect(center, centers[i]);
        }
        if (windows) {
          final marker = find.byWidgetPredicate(
            (widget) =>
                widget is Container &&
                widget.constraints?.maxWidth == 16 &&
                widget.constraints?.maxHeight == 3,
          );
          expect(marker, findsOneWidget);
          final active = tester
              .widget<DeskKiteMonitorStrip>(find.byType(DeskKiteMonitorStrip))
              .selected;
          final mark = tester.getRect(marker);
          expect(
            mark.center.dx,
            closeTo(
              strip.left + (active + .5) * DeskKiteMonitorStrip.tabWidth,
              .1,
            ),
          );
          expect(mark.bottom, closeTo(strip.bottom - 5, .1));
          expect(
            tester.widget<Text>(find.text('显示屏 1')).style?.fontFamily,
            DeskKiteWindowsSessionStyle.font,
          );
          return;
        }
        for (var i = 0; i < 2; i++) {
          final rect = tester.getRect(clipFinder.at(i));
          final outline = tester
              .widget<ClipPath>(clipFinder.at(i))
              .clipper!
              .getClip(rect.size);
          expect(rect.top + outline.getBounds().top, strip.top + 5);
          expect(rect.top + outline.getBounds().bottom, strip.bottom);
          // The curved foot widens below the straight side and touches the desktop.
          for (final x in [5.0, rect.width - 5]) {
            expect(outline.contains(Offset(x, 31)), isFalse);
            expect(outline.contains(Offset(x, 39.8)), isTrue);
          }
        }
      }

      final backgrounds = find.descendant(
        of: find.byType(DeskKiteMonitorStrip),
        matching: find.byType(AnimatedContainer),
      );
      Color? surface(int i) =>
          tester.widget<AnimatedContainer>(backgrounds.at(i)).decoration
              is BoxDecoration
          ? (tester.widget<AnimatedContainer>(backgrounds.at(i)).decoration
                    as BoxDecoration)
                .color
          : null;
      expectAligned();
      expect(surface(0), Colors.white);
      expect(surface(1), Colors.transparent);
      final hint = find.ancestor(
        of: find.text('2560×1440'),
        matching: find.byType(AnimatedOpacity),
      );
      double hintOpacity() => tester.widget<AnimatedOpacity>(hint).opacity;
      expect(hintOpacity(), 0);
      final labelCenter = tester.getCenter(find.text('显示屏 2'));
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      addTearDown(mouse.removePointer);
      await mouse.addPointer(location: Offset.zero);
      await mouse.moveTo(labelCenter);
      await tester.pumpAndSettle();
      expect(hintOpacity(), 1);
      expect(surface(1), isNot(Colors.transparent));
      expectAligned();
      expect(selections, isEmpty);
      await mouse.moveTo(Offset.zero);
      await tester.pumpAndSettle();
      expect(hintOpacity(), 0);
      expectAligned();
      expect(selections, isEmpty);
      await mouse.moveTo(labelCenter);
      await mouse.down(labelCenter);
      await mouse.up();
      await tester.pumpAndSettle();
      expect(selections, [1]);
      expect(surface(1), Colors.white);
      expectAligned();
    },
    variant: TargetPlatformVariant({
      TargetPlatform.macOS,
      TargetPlatform.windows,
    }),
  );

  testWidgets(
    'keyboard switching exposes the active monitor and complete model name',
    (tester) async {
      final selections = <int>[];
      const second = '显示屏 2 (JU27F160L)';
      await showStrip(
        tester,
        labels: ['显示屏 1 (JU24F160L)', second],
        resolutions: ['3840 × 2160', '2560 × 1440'],
        record: selections.add,
      );
      final target = find.bySemanticsLabel('$second，2560 × 1440');
      expect(target, findsOneWidget);
      final before = tester.getCenter(find.text(second));
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      expect(selections, isEmpty);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(selections, [1]);
      expect(
        tester.getSemantics(target),
        isSemantics(isButton: true, isSelected: true, hasTapAction: true),
      );
      expect(tester.getCenter(find.text(second)), before);
    },
    variant: TargetPlatformVariant({
      TargetPlatform.macOS,
      TargetPlatform.windows,
    }),
  );
}
