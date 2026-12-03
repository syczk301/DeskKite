const deskKiteBitrates = [8, 15, 20, 30];
const deskKiteBitrateKey = 'deskkite-target-mbps';

int deskKiteBitrate(String? stored) {
  final value = int.tryParse(stored ?? '');
  return deskKiteBitrates.contains(value) ? value! : deskKiteBitrates.first;
}

// RustDesk sends custom quality in units of 2% of the per-display base rate.
int deskKiteQualityFor(int mbps, int width, int height) {
  const anchors = [
    (640 * 480, 400), (800 * 600, 500), (1024 * 768, 800),
    (1280 * 720, 1000), (1366 * 768, 1100), (1440 * 900, 1300),
    (1600 * 900, 1500), (1920 * 1080, 2073), (2048 * 1080, 2200),
    (2560 * 1440, 3000), (3440 * 1440, 4000), (3840 * 2160, 5000),
    (7680 * 4320, 12000),
  ];
  final pixels = width > 0 && height > 0 ? width * height : 1920 * 1080;
  final nearest = anchors.reduce((a, b) =>
      (a.$1 - pixels).abs() <= (b.$1 - pixels).abs() ? a : b);
  final kbps = (nearest.$2 * pixels / nearest.$1).round().clamp(1, 120000);
  return (mbps * 50000 / kbps).round();
}
