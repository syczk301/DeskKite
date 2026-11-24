import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import '../lib/desktop/widgets/deskkite_monitor_strip.dart';

void main() {
  for (final width in [180.0, 560.0]) {
    testWidgets('display switching stays reachable at width $width', (tester) async {
      var selected = 0;
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: Center(
        child: SizedBox(width: width, child: StatefulBuilder(
          builder: (context, update) => DeskKiteMonitorStrip(
            labels: const ['显示屏 1', '显示屏 2', '显示屏 3'],
            tooltips: const ['3840 × 2160', '2560 × 1440', '1920 × 1080'],
            selected: selected,
            onSelected: (i) => update(() => selected = i),
          ),
        )),
      ))));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('显示屏 3'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('显示屏 3'));
      await tester.pumpAndSettle();
      expect(selected, 2);
      expect(tester.takeException(), isNull);
    });
  }
}
