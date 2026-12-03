import 'package:flutter/widgets.dart' show VoidCallback;
import 'package:flutter_hbb/common.dart'
    show OverlayDialogManager, SessionID, isTest;
import 'package:flutter_hbb/generated_bridge.dart' show RustdeskImpl;
import 'package:flutter_hbb/models/model.dart' show FFI;
import 'package:flutter_hbb/models/platform_model.dart' show platformFFI;
import 'package:flutter_test/flutter_test.dart';

class _Binding extends Fake implements RustdeskImpl {
  SessionID? reconnectedSession;
  @override
  String getLocalFlutterOption({required String k, dynamic hint}) => '';
  @override
  bool isDisableAb({dynamic hint}) => false;
  @override
  bool isDisableAccount({dynamic hint}) => false;
  @override
  bool isDisableGroupPanel({dynamic hint}) => false;
  @override
  String mainGetLocalOption({required String key, dynamic hint}) => '';
  @override
  String translate({
    required String name,
    required String locale,
    dynamic hint,
  }) => name;
  @override
  Future<void> sessionSendMouse({
    required SessionID sessionId,
    required String msg,
    dynamic hint,
  }) async {}
  @override
  Future<void> sessionReconnect({
    required SessionID sessionId,
    required bool forceRelay,
    dynamic hint,
  }) async {
    reconnectedSession = sessionId;
  }
}

class _Dialogs extends OverlayDialogManager {
  @override
  String showLoading(
    String text, {
    bool clickMaskDismiss = false,
    bool showCancel = true,
    VoidCallback? onCancel,
    String? tag,
  }) => 'loading';
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Binding bridge;
  final previousTestMode = isTest;
  setUpAll(() => isTest = true); // Skip the connection-manager polling timer.
  tearDownAll(() => isTest = previousTestMode);
  setUp(() {
    bridge = _Binding();
    platformFFI.setBindingForTesting(bridge);
  });

  test(
    'the native desktop constructor creates FFI and all session diagnostics from cold start',
    () {
      final ffi = FFI(null);
      expect(ffi.ffiModel.sessionId, ffi.sessionId);
      expect(ffi.ffiModel.connectedAt, isNull);
      expect(ffi.qualityMonitorModel.data.delay, isNull);
      expect(ffi.qualityMonitorModel.data.link.bandwidth, isNull);
    },
  );

  for (final reconnect in [false, true]) {
    test(
      'old diagnostics are removed by ${reconnect ? 'reconnect' : 'clear'}',
      () async {
        final ffi = FFI(null);
        final events = ffi.ffiModel.startEventListener(
          ffi.sessionId,
          'test-peer',
        );
        await events({
          'name': 'connection_ready',
          'secure': 'true',
          'direct': 'true',
          'stream_type': 'TCP',
          'local_ip': '192.0.2.10',
          'peer_ip': '198.51.100.4',
        });
        ffi.ffiModel.pi.platformAdditions['deskkite_peer_ip'] = '198.51.100.4';
        await events({
          'name': 'update_quality_status',
          'speed': '50.00kB/s',
          'delay': '17',
          'fps': '{"0":60}',
          'display_diagnostics': '{"0":{"decode_ms":8}}',
          'host_display_diagnostics': '{"0":{"capture":"DXGI"}}',
        });
        final old = ffi.qualityMonitorModel.data;
        expect(ffi.ffiModel.connectedAt, isNotNull);
        expect(ffi.ffiModel.cachedPeerData.peerIp, '198.51.100.4');
        expect(old.delay, '17');
        expect(old.link.fps(0), '60');
        expect(old.link.frameDelay(0), isNotNull);
        expect(old.link.capture(0), 'DXGI');
        expect(old.link.bandwidth, isNotNull);
        if (reconnect) {
          ffi.ffiModel.reconnect(_Dialogs(), ffi.sessionId, false);
          expect(bridge.reconnectedSession, ffi.sessionId);
        } else {
          ffi.ffiModel.clear();
        }
        expect(ffi.ffiModel.connectedAt, isNull);
        expect(ffi.ffiModel.cachedPeerData.localIp, isNull);
        expect(ffi.ffiModel.cachedPeerData.peerIp, isNull);
        expect(ffi.ffiModel.pi.platformAdditions['deskkite_peer_ip'], isNull);
        final reset = ffi.qualityMonitorModel.data;
        expect(reset.delay, isNull);
        expect(reset.link.fps(0), isNull);
        expect(reset.link.frameDelay(0), isNull);
        expect(reset.link.capture(0), isNull);
        expect(reset.link.bandwidth, isNull);
      },
    );
  }
}
