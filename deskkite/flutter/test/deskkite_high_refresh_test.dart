import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('session offers 160 FPS only with a compatible peer capability', () {
    final peer = PeerInfo();
    expect(peer.maxCustomFps, 120);
    for (final invalid in [null, '160', false, 90]) {
      peer.platformAdditions['max_custom_fps'] = invalid;
      expect(peer.maxCustomFps, 120);
    }
    for (final advertised in [160, 240]) {
      peer.platformAdditions['max_custom_fps'] = advertised;
      expect(peer.maxCustomFps, 160);
    }
  });
}
