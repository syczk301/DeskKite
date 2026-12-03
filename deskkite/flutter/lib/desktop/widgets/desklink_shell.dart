import 'package:flutter/material.dart';

class DeskLinkShell extends StatelessWidget {
  const DeskLinkShell(
      {super.key,
      required this.identity,
      required this.content,
      required this.recent,
      required this.onRemote,
      required this.onRecent,
      required this.onSettings,
      required this.remoteLabel,
      required this.recentLabel,
      required this.settingsLabel,
      this.devices = const SizedBox.shrink(),
      this.onFavorites,
      this.favorites = false,
      this.settingsSelected = false,
      this.favoritesLabel = '收藏设备',
      this.remoteSelected});
  final Widget identity, content, devices;
  final bool recent, favorites, settingsSelected;
  final bool? remoteSelected;
  final VoidCallback onRemote, onRecent;
  final VoidCallback? onSettings, onFavorites;
  final String remoteLabel, recentLabel, settingsLabel, favoritesLabel;

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    final foreground = dark ? Colors.white : const Color(0xFF242629);
    Widget item(
            IconData icon, String label, bool selected, VoidCallback? action) =>
        Padding(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 2),
            child: Material(
                color: selected
                    ? (dark ? const Color(0xFF383B41) : const Color(0xFFE2E3E5))
                    : Colors.transparent,
                borderRadius: BorderRadius.circular(8),
                child: ListTile(
                    dense: true,
                    contentPadding: const EdgeInsets.symmetric(horizontal: 16),
                    leading:
                        Icon(icon, color: const Color(0xFF347FFF), size: 23),
                    title: Text(label,
                        style: TextStyle(fontSize: 14, color: foreground)),
                    onTap: action)));
    Widget heading(IconData icon, String label) => Padding(
        padding: const EdgeInsets.fromLTRB(23, 20, 18, 10),
        child: Row(children: [
          Icon(icon, size: 19, color: foreground),
          const SizedBox(width: 10),
          Expanded(
              child: Text(label,
                  style: TextStyle(
                      fontSize: 14,
                      fontWeight: FontWeight.w500,
                      color: foreground))),
          const SizedBox(width: 18)
        ]));
    return Row(children: [
      SizedBox(
          width: 228,
          child: ColoredBox(
              color: dark ? const Color(0xFF22252B) : const Color(0xFFF7F7F8),
              child: Column(children: [
                Padding(
                    padding: const EdgeInsets.fromLTRB(24, 18, 24, 6),
                    child: Row(children: [
                      Image.asset('assets/desklink-icon.png',
                          width: 28, height: 28),
                      const SizedBox(width: 9),
                      const Text('DeskKite',
                          style: TextStyle(
                              fontWeight: FontWeight.w600, fontSize: 17)),
                    ])),
                Expanded(
                    child: ListView(padding: EdgeInsets.zero, children: [
                  heading(Icons.devices_outlined, '我的设备'),
                  devices,
                  item(Icons.apps_rounded, recentLabel, recent && !favorites,
                      onRecent),
                  heading(Icons.crop_free_rounded, '远程协助'),
                  item(Icons.screen_share_outlined, remoteLabel,
                      remoteSelected ?? (!recent && !favorites), onRemote),
                  if (onFavorites != null)
                    item(Icons.bookmark_outlined, favoritesLabel, favorites,
                        onFavorites),
                  const SizedBox(height: 20),
                  identity,
                ])),
                if (onSettings != null)
                  item(Icons.settings_outlined, settingsLabel, settingsSelected,
                      onSettings),
                const SizedBox(height: 12),
              ]))),
      const VerticalDivider(width: 1, thickness: 1),
      Expanded(
          child: ColoredBox(
              color: dark ? const Color(0xFF191C22) : Colors.white,
              child: content)),
    ]);
  }
}
