import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_hbb/generated_bridge.dart' show RustdeskImpl;
import 'package:flutter_hbb/models/platform_model.dart' show platformFFI;
import 'package:flutter_hbb/desktop/pages/desktop_setting_page.dart';
import 'package:flutter_hbb/desktop/widgets/deskkite_account.dart';

class _Options extends Fake implements RustdeskImpl {
  final values = <String, String>{};
  @override
  String mainGetLocalOption({required String key, dynamic hint}) =>
      values[key] ?? '';
  @override
  Future<void> mainSetLocalOption(
      {required String key, required String value, dynamic hint}) async {
    values[key] = value;
  }
}

void main() {
  test('unlock survives rebuilding both pages and a manual relock', () async {
    platformFFI.setBindingForTesting(_Options());
    final lock = DeskKiteSettingsLock();
    expect(lock.value, isTrue);
    await lock.change(false);
    final restored = DeskKiteSettingsLock();
    expect(restored.value, isFalse);
    await restored.change(true);
    expect(DeskKiteSettingsLock().value, isTrue);
  });
  testWidgets('account panel opens login and invite registration',
      (tester) async {
    await tester.pumpWidget(
        const MaterialApp(home: Scaffold(body: DeskKiteAccountPanel())));
    await tester.tap(find.text('登录 / 注册'));
    await tester.pumpAndSettle();
    expect(find.byType(TextField), findsNWidgets(2));
    await tester.tap(find.text('注册账号'));
    await tester.pumpAndSettle();
    expect(find.text('一次性邀请码'), findsOneWidget);
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);
  });
}
