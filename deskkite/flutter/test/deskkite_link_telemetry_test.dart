import 'package:flutter_hbb/models/deskkite_link_telemetry.dart';
import 'package:flutter_test/flutter_test.dart';

double inMbps(String formatted) {
  final number = double.parse(
    RegExp(r'\d+(?:\.\d+)?').firstMatch(formatted)![0]!,
  );
  if (RegExp(r'Gb', caseSensitive: false).hasMatch(formatted)) {
    return number * 1000;
  }
  if (RegExp(r'Mb', caseSensitive: false).hasMatch(formatted)) {
    return number;
  }
  if (RegExp(r'Kb', caseSensitive: false).hasMatch(formatted)) {
    return number / 1000;
  }
  return number / 1000000;
}

void main() {
  test('probe loss distinguishes zero, missing data and a changed ICE pair', () {
    final link = DeskKiteLinkTelemetry();
    void sample(String route) => link.update({'speed': '1kB/s', 'route_diagnostics': route});
    sample('{"local":"192.0.2.1","remote":"2001:db8::2","loss_tenths":0}');
    expect(link.probeLoss, '0.0%（往返探测）');
    expect(link.routePeerIp, '2001:db8::2');
    link.update({'delay': '3'});
    expect(link.routeLocalIp, '192.0.2.1');
    sample('{"local":"192.0.2.3","remote":null,"loss_tenths":25}');
    expect(link.probeLoss, '2.5%（往返探测）');
    expect(link.routePeerIp, isNull);
    sample('{}');
    expect(link.probeLoss, isNull);
  });
  test(
    'an unmeasured session and RTT-only updates have no frame or bandwidth samples',
    () {
      final telemetry = DeskKiteLinkTelemetry();
      telemetry.update({'delay': '18', 'fps': '{}', 'speed': ''});
      expect(telemetry.bandwidth, isNull);
      for (final display in [-1, 0, 1]) {
        expect(telemetry.fps(display), isNull);
        expect(telemetry.frameDelay(display), isNull);
        expect(telemetry.codecImplementation(display), isNull);
        expect(telemetry.capture(display), isNull);
      }
    },
  );
  const twoScreens = {
    'name': 'update_quality_status',
    'speed': '1000.00kB/s',
    'fps': '{"1":37,"0":59}',
    'display_diagnostics':
        '{"1":{"decode_ms":22,"decoder":"software"},"0":{"decode_ms":7,"decoder":"hardware"}}',
    'host_display_diagnostics':
        '{"1":{"capture":"GDI","encoder":"software"},"0":{"capture":"DXGI","encoder":"hardware"}}',
  };

  test(
    'each monitor retains its own frame, codec and capture data through RTT-only samples',
    () {
      final telemetry = DeskKiteLinkTelemetry()..update(twoScreens);
      void expectScreens() {
        expect(telemetry.fps(0), '59');
        expect(telemetry.fps(1), '37');
        expect(telemetry.frameDelay(0), contains('7 ms'));
        expect(telemetry.frameDelay(1), contains('22 ms'));
        expect(telemetry.codecImplementation(0), contains('硬'));
        expect(telemetry.codecImplementation(1), contains('软'));
        expect(telemetry.capture(0), 'DXGI');
        expect(telemetry.capture(1), 'GDI');
        expect(telemetry.fps(2), isNull);
        expect(telemetry.capture(2), isNull);
        expect(inMbps(telemetry.bandwidth!), closeTo(8.192, .05));
      }

      expectScreens();
      telemetry.update({
        'name': 'update_quality_status',
        'delay': '41',
        'target_bitrate': '8000',
        'speed': '',
        'fps': '{}',
        'codec_format': '',
        'chroma': '',
        'display_diagnostics': '',
        'host_display_diagnostics': '',
      });
      expectScreens();
      telemetry.update({'speed': '50.00kB/s', 'fps': '{"1":0}'});
      expect(inMbps(telemetry.bandwidth!), closeTo(.4096, .0001));
      expect(telemetry.fps(0), isNull);
      expect(telemetry.fps(1), '0');
    },
  );

  test(
    'all-display view lists differing values in display order without summing FPS',
    () {
      final telemetry = DeskKiteLinkTelemetry()..update(twoScreens);
      for (final (value, first, second) in [
        (telemetry.fps(-1), '59', '37'),
        (telemetry.frameDelay(-1), '7 ms', '22 ms'),
        (telemetry.capture(-1), 'DXGI', 'GDI'),
        (telemetry.codecImplementation(-1), '硬', '软'),
      ]) {
        expect(value, contains(first));
        expect(value, contains(second));
        expect(value!.indexOf(first), lessThan(value.indexOf(second)));
      }
      telemetry.update({
        'host_display_diagnostics':
            '{"1":{"capture":"DXGI"},"0":{"capture":"DXGI"}}',
      });
      expect(telemetry.capture(-1), 'DXGI');
      telemetry.update({
        'speed': '0.00kB/s',
        'fps': '{}',
        'display_diagnostics': '{}',
        'host_display_diagnostics': '{}',
      });
      expect(inMbps(telemetry.bandwidth!), 0);
      expect(telemetry.fps(-1), isNull);
      expect(telemetry.frameDelay(-1), isNull);
      expect(telemetry.capture(-1), isNull);
      expect(telemetry.codecImplementation(-1), isNull);
    },
  );
}
