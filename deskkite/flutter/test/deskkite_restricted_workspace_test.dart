import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart' show ColorThemeExtension;
import 'package:flutter_hbb/desktop/pages/connection_page.dart';
import 'package:flutter_hbb/desktop/widgets/personal_devices_workspace.dart';
import 'package:flutter_hbb/generated_bridge.dart' show RustdeskImpl;
import 'package:flutter_hbb/models/platform_model.dart' show platformFFI;
import 'package:flutter_test/flutter_test.dart';
import 'package:get/get.dart';

class _StoredDevices extends Fake implements RustdeskImpl {
  @override
  String mainGetLocalOption({required String key, dynamic hint}) => key ==
          'personal-devices-v1'
      ? '[{"id":"123000001","name":"Office"},{"id":"123000002","name":"Studio"}]'
      : '';

  @override
  String mainGetLoginDeviceInfo({dynamic hint}) => '{"name":"Home Mac"}';

  @override
  Future<String> mainGetMyId({dynamic hint}) async => '123000003';

  @override
  String mainGetAppNameSync({dynamic hint}) => 'DeskKite';

  @override
  bool isCustomClient({dynamic hint}) => false;

  final defaults = <String, String>{};
  @override
  String mainGetUserDefaultOption({required String key, dynamic hint}) => defaults[key] ?? '';
  @override
  Future<void> mainSetUserDefaultOption({required String key, required String value, dynamic hint}) async {
    defaults[key] = value;
  }
  @override
  String mainGetBuildinOption({required String key, dynamic hint}) => '';
  @override
  bool mainIsOptionFixed({required String key, dynamic hint}) => false;
  @override
  Future<String> mainGetLangs({dynamic hint}) async => '[["en","English"]]';

  @override
  bool isIncomingOnly({dynamic hint}) => false;

  @override
  Future<String> mainGetConnectStatus({dynamic hint}) async =>
      '{"status_num":1,"video_conn_count":1}';

  @override
  Future<bool> mainIsUsingPublicServer({dynamic hint}) async => true;

  @override
  String translate(
          {required String name, required String locale, dynamic hint}) =>
      name;
}

Future<void> _openRestrictedWorkspace(WidgetTester tester) async {
  platformFFI.setBindingForTesting(_StoredDevices());
  Get.put<RxBool>(true.obs, tag: 'stop-service');
  addTearDown(() => Get.delete<RxBool>(tag: 'stop-service'));
  await tester.binding.setSurfaceSize(const Size(1024, 720));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(MaterialApp(
    theme: ThemeData(extensions: [ColorThemeExtension.light]),
      home: Scaffold(
    body: PersonalDevicesWorkspace(
      remoteActionsRestricted: true,
      onSettings: () => fail('Remote input opened the local administration page'),
      identity: Text('本机凭据测试占位'),
    ),
  )));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('overview counts and finds this computer without a self connection',
      (tester) async {
    await _openRestrictedWorkspace(tester);
    expect(find.text('电脑  3'), findsOneWidget);
    expect(find.text('Home Mac'), findsOneWidget);
    expect(find.text('本机'), findsOneWidget);
    expect(find.textContaining('123000003'), findsNothing);
    final tile = find.ancestor(of: find.text('Home Mac'), matching: find.byType(ListTile));
    expect(tester.widget<ListTile>(tile).onTap, isNull);
    await tester.enterText(find.byType(TextField), '本机');
    await tester.pump();
    expect(find.text('Home Mac'), findsOneWidget);
    expect(find.text('ID  123000001'), findsNothing);
  });

  testWidgets(
      'restricted overview filters devices and allows cancelling an add',
      (tester) async {
    await _openRestrictedWorkspace(tester);
    await tester.enterText(find.byType(TextField), 'Studio');
    await tester.pump();
    expect(find.text('ID  123000001'), findsNothing);
    expect(find.text('ID  123000002'), findsOneWidget);
    expect(find.byTooltip('设备操作'), findsNothing);
    expect(find.text('Start service', skipOffstage: false), findsNothing);

    await tester.tap(find.text('添加设备'));
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsOneWidget);
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);
    expect(find.text('ID  123000002'), findsOneWidget);
  });

  testWidgets('remote settings can change a display preference and return home', (tester) async {
    await _openRestrictedWorkspace(tester);
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Theme'), findsOneWidget);
    expect(find.text('Language'), findsOneWidget);
    expect(find.text('本机连接信息', skipOffstage: false), findsNothing);
    expect(find.text('本机凭据测试占位', skipOffstage: false), findsNothing);
    final adaptive = find.text('Scale adaptive');
    await tester.scrollUntilVisible(adaptive, 150, scrollable: find.descendant(of: find.byType(ListView).last, matching: find.byType(Scrollable)).first);
    await tester.tap(adaptive);
    await tester.pumpAndSettle();
    expect((platformFFI.ffiBind as _StoredDevices).defaults.values, contains('adaptive'));
    await tester.tap(find.text('设备总览').first);
    await tester.pumpAndSettle();
    expect(find.text('ID  123000001'), findsOneWidget);
  });

  testWidgets(
      'restricted assistance and history keep the local controls unmounted',
      (tester) async {
    await _openRestrictedWorkspace(tester);
    for (final section in ['临时协助', '连接记录', 'Office']) {
      await tester.tap(find.text(section).first);
      await tester.pumpAndSettle();
      expect(find.textContaining('请在这台 Windows 电脑上'), findsOneWidget);
      expect(find.text('ID  123000001'), findsNothing);
      expect(find.byType(ConnectionPage, skipOffstage: false), findsNothing);
      expect(find.text('本机凭据测试占位', skipOffstage: false), findsNothing);
      await tester.tap(find.text('设备总览').first);
      await tester.pumpAndSettle();
      expect(find.text('ID  123000001'), findsOneWidget);
    }
  });
}
