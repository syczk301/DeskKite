import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/desktop/widgets/deskkite_link_status.dart';
import 'package:flutter_test/flutter_test.dart';

const _sample = DeskKiteLinkDetails(
  frameDelay: '22 ms',
  fps: '60',
  bandwidth: '7.4 Mbps',
  loss: '0.0%',
  channel: 'UDP 安全直连',
  peerIp: '192.0.2.10',
  localIp: '198.51.100.8',
  clientVersion: '1.5.3',
  clientSystem: 'macOS',
  codecImplementation: '硬件解码',
  codec: 'H.265',
  capture: 'DXGI',
);

void main() {
  testWidgets(
    'button toggles live link details and outside input is consumed',
    (tester) async {
      final details = ValueNotifier(_sample);
      final delay = ValueNotifier(13);
      addTearDown(details.dispose);
      addTearDown(delay.dispose);
      var remoteDown = 0;
      await tester.pumpWidget(
        MaterialApp(
          home: Material(
            child: Column(
              children: [
                ValueListenableBuilder(
                  valueListenable: details,
                  builder: (context, values, _) => ValueListenableBuilder(
                    valueListenable: delay,
                    builder: (context, lag, _) => DeskKiteLinkStatus(
                      connectedAt: null,
                      delayMs: lag,
                      details: values,
                    ),
                  ),
                ),
                Expanded(
                  child: Listener(
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: (_) => remoteDown++,
                  ),
                ),
              ],
            ),
          ),
        ),
      );
      final trigger = find.bySemanticsLabel('连接详情');
      await tester.tap(trigger);
      await tester.pumpAndSettle();
      expect(find.text('网络延时: 13 ms'), findsOneWidget);
      final values = [
        '22 ms',
        '60',
        '7.4 Mbps',
        '0.0%',
        'UDP 安全直连',
        '192.0.2.10',
        '198.51.100.8',
        '1.5.3',
        'macOS',
        '硬件解码',
        'H.265',
        'DXGI',
      ];
      final left = tester.getTopLeft(find.text(values.first)).dx;
      for (final v in values) {
        expect(tester.getTopLeft(find.text(v)).dx, closeTo(left, .1));
      }
      await tester.tap(find.text('192.0.2.10'));
      await tester.pump();
      expect(remoteDown, 0);
      expect(find.text('客户端版本：'), findsOneWidget);
      details.value = const DeskKiteLinkDetails(codec: 'AV1');
      delay.value = 41;
      await tester.pumpAndSettle();
      expect(find.text('网络延时: 41 ms'), findsOneWidget);
      expect(find.text('AV1'), findsOneWidget);
      expect(find.text('未上报'), findsNWidgets(11));
      await tester.tapAt(const Offset(10, 200));
      await tester.pumpAndSettle();
      expect(find.text('AV1'), findsNothing);
      expect(remoteDown, 0);
      await tester.tapAt(const Offset(10, 200));
      expect(remoteDown, 1);
      await tester.tap(trigger);
      await tester.pumpAndSettle();
      await tester.tapAt(tester.getCenter(trigger));
      await tester.pumpAndSettle();
      expect(find.text('AV1'), findsNothing);
    },
  );

  testWidgets(
    'Tab and Enter open details, Escape and Tab restore keyboard traversal',
    (tester) async {
      final next = FocusNode();
      addTearDown(next.dispose);
      await tester.pumpWidget(
        MaterialApp(
          home: Material(
            child: Row(
              children: [
                const DeskKiteLinkStatus(connectedAt: null, delayMs: null),
                TextButton(
                  focusNode: next,
                  onPressed: () {},
                  child: const Text('下一个'),
                ),
              ],
            ),
          ),
        ),
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(find.text('网络延时: 未上报'), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.text('帧率：'), findsNothing);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      expect(find.text('帧率：'), findsNothing);
      expect(next.hasFocus, isTrue);
    },
  );

  testWidgets(
    'Windows signal command keeps a 32-point target without a timer',
    (tester) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Material(
            child: Center(
              child: DeskKiteLinkStatus(connectedAt: null, delayMs: 27),
            ),
          ),
        ),
      );
      final command = find.byType(TextButton);
      expect(tester.getSize(command), const Size(32, 32));
      await tester.tap(command);
      await tester.pumpAndSettle();
      expect(find.text('网络延时: 27 ms'), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.text('网络延时: 27 ms'), findsNothing);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.windows),
  );

  for (final align in [Alignment.topLeft, Alignment.topRight]) {
    testWidgets('short dark window keeps panel inside for $align', (
      tester,
    ) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(230, 200);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      await tester.pumpWidget(
        MaterialApp(
          theme: ThemeData.dark(),
          home: Material(
            child: Align(
              alignment: align,
              child: const DeskKiteLinkStatus(
                connectedAt: null,
                delayMs: 136,
                details: _sample,
              ),
            ),
          ),
        ),
      );
      final trigger = find.bySemanticsLabel('连接详情');
      await tester.tap(trigger);
      await tester.pumpAndSettle();
      final panel = tester.getRect(find.byType(SingleChildScrollView));
      expect(panel.left, greaterThanOrEqualTo(0));
      expect(panel.right, lessThanOrEqualTo(230));
      expect(panel.top, greaterThan(tester.getBottomLeft(trigger).dy));
      expect(panel.bottom, lessThanOrEqualTo(200));
      await tester.drag(
        find.byType(SingleChildScrollView),
        const Offset(0, -280),
      );
      await tester.pumpAndSettle();
      expect(find.text('DXGI').hitTestable(), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }
}
