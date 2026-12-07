import 'package:flutter_hbb/models/model.dart' show FfiModel;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_hbb/desktop/widgets/deskkite_security.dart';

void main() {
  test('Privacy success uses the shield, errors still show a dialog', () {
    for (final text in ['Enter privacy mode', 'Exit privacy mode']) {
      expect(FfiModel.needsPrivacyDialog('custom-nocancel', text), isFalse);
      expect(FfiModel.needsPrivacyDialog('custom-error', text), isTrue);
    }
    expect(FfiModel.needsPrivacyDialog('custom-error', 'Peer denied'), isTrue);
    expect(FfiModel.needsPrivacyDialog('custom-error', 'Peer exit'), isTrue);
    expect(FfiModel.needsPrivacyDialog('custom-nocancel', 'Other'), isTrue);
  });

  for (final readOnly in [false, true]) {
    testWidgets('Shield opens session controls (read only: $readOnly)',
        (tester) async {
      int mode = 0;
      bool mute = false, lock = false;
      await tester.pumpWidget(MaterialApp(
          theme: ThemeData(
              platform:
                  readOnly ? TargetPlatform.macOS : TargetPlatform.windows),
          home: Scaffold(
              body: Align(
                  alignment: Alignment.topLeft,
                  child: DeskKiteSecurityButton(
                      child: const Icon(Icons.shield),
                      panel: (_) => StatefulBuilder(
                          builder: (_, update) => DeskKiteSecurityPanel(
                              protected: mode != 0,
                              readOnly: readOnly,
                              modes: const ['隐私屏保', '虚拟显示器'],
                              selected: mode,
                              onMode: (v) => update(() => mode = v),
                              muted: mute,
                              muteHint: mute ? '已静音' : '未静音',
                              onMute: (v) => update(() => mute = v),
                              locked: lock,
                              onLock: (v) => update(() => lock = v))))))));
      await tester.tap(find.byIcon(Icons.shield));
      await tester.pumpAndSettle();
      expect(find.text('未防护'), findsOneWidget);
      expect(find.byType(Switch), findsNWidgets(2));
      expect(tester.getCenter(find.byType(Switch).first).dx,
          tester.getCenter(find.byType(Switch).last).dx);
      if (readOnly) {
        expect(
            tester
                .widget<DropdownButton<int>>(find.byType(DropdownButton<int>))
                .onChanged,
            isNull);
        for (final s in tester.widgetList<Switch>(find.byType(Switch))) {
          expect(s.onChanged, isNull);
        }
      } else {
        await tester.tap(find.byType(DropdownButton<int>));
        await tester.pumpAndSettle();
        await tester.tap(find.text('隐私屏保').last);
        await tester.pumpAndSettle();
        expect(find.text('已防护'), findsOneWidget);
        await tester.tap(find.byType(Switch).first);
        await tester.pumpAndSettle();
        await tester.tap(find.byType(Switch).last);
        await tester.pumpAndSettle();
        expect(mute && lock, isTrue);
      }
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.text('安全状态'), findsNothing);
    });
  }
}
