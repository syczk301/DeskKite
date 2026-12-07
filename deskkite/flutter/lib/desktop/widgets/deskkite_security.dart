import 'dart:math' as math;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'deskkite_windows_session_style.dart';
import 'deskkite_design.dart' show kiteFontFamily;

class DeskKiteSecurityButton extends StatefulWidget {
  const DeskKiteSecurityButton(
      {super.key, required this.child, required this.panel});
  final Widget child;
  final WidgetBuilder panel;
  @override
  State<DeskKiteSecurityButton> createState() => _SecurityButtonState();
}

class _SecurityButtonState extends State<DeskKiteSecurityButton> {
  final portal = OverlayPortalController();
  void close() => setState(portal.hide);
  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    return OverlayPortal.overlayChildLayoutBuilder(
      controller: portal,
      overlayChildBuilder: (context, info) {
        final rect = MatrixUtils.transformRect(
            info.childPaintTransform, Offset.zero & info.childSize);
        final width =
            math.min(296.0, math.max(0.0, info.overlaySize.width - 16));
        final top = rect.bottom + 6;
        return Stack(children: [
          Positioned.fill(
              child: ModalBarrier(
                  color: Colors.transparent,
                  onDismiss: close,
                  semanticsLabel: '收起安全状态')),
          Positioned(
              width: width,
              top: top,
              left: (rect.center.dx - width / 2)
                  .clamp(8.0, math.max(8.0, info.overlaySize.width - width - 8))
                  .toDouble(),
              child: CallbackShortcuts(
                  bindings: {
                    const SingleActivator(LogicalKeyboardKey.escape): close
                  },
                  child: Focus(
                      autofocus: true,
                      child: Material(
                          color: dark ? const Color(0xff292d34) : Colors.white,
                          elevation: 7,
                          shadowColor: Colors.black45,
                          clipBehavior: Clip.antiAlias,
                          shape: RoundedRectangleBorder(
                              borderRadius: BorderRadius.circular(10),
                              side: BorderSide(
                                  color: dark
                                      ? Colors.white24
                                      : const Color(0xffe0e1e4))),
                          child: ConstrainedBox(
                              constraints: BoxConstraints(
                                  maxHeight: math.max(
                                      0, info.overlaySize.height - top - 8)),
                              child: SingleChildScrollView(
                                  primary: false,
                                  child: widget.panel(context))))))),
        ]);
      },
      child: Semantics(
          button: true,
          label: '安全状态',
          expanded: portal.isShowing,
          child: Material(
              color: portal.isShowing ? Colors.black12 : Colors.transparent,
              borderRadius: BorderRadius.circular(6),
              child: InkWell(
                  borderRadius: BorderRadius.circular(6),
                  onTap: () => setState(portal.toggle),
                  child: SizedBox.square(
                      dimension: 26, child: Center(child: widget.child))))),
    );
  }
}

class DeskKiteSecurityPanel extends StatelessWidget {
  const DeskKiteSecurityPanel(
      {super.key,
      required this.protected,
      required this.modes,
      required this.selected,
      required this.onMode,
      required this.muted,
      required this.onMute,
      required this.muteHint,
      required this.locked,
      required this.onLock,
      required this.readOnly});
  final bool protected, locked, readOnly;
  final bool? muted;
  final String muteHint;
  final List<String> modes;
  final int selected;
  final ValueChanged<int>? onMode;
  final ValueChanged<bool>? onMute, onLock;

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    final win = DeskKiteWindowsSessionStyle.applies(context);
    final ink = dark ? Colors.white : const Color(0xff171a20);
    final sub = dark ? Colors.white70 : const Color(0xff686e78);
    final line = Divider(
        height: 1,
        thickness: 1,
        color: dark ? Colors.white12 : const Color(0xffe9e9ec));
    Widget toggle(bool? value, ValueChanged<bool>? change) =>
        Row(mainAxisSize: MainAxisSize.min, children: [
          Text(
              value == null
                  ? '—'
                  : value
                      ? '开'
                      : '关',
              style: TextStyle(color: change == null ? sub : ink)),
          const SizedBox(width: 8),
          Switch(
              value: value ?? false,
              onChanged: readOnly ? null : change,
              activeThumbColor: Colors.white,
              activeTrackColor: const Color(0xff3978ff),
              inactiveTrackColor:
                  dark ? Colors.white24 : const Color(0xffc4c9d1),
              inactiveThumbColor: Colors.white,
              trackOutlineColor:
                  const WidgetStatePropertyAll(Colors.transparent),
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap),
        ]);
    Widget row(IconData icon, String name, String hint, Widget action) =>
        Padding(
            padding: const EdgeInsets.symmetric(vertical: 11),
            child: Row(children: [
              Expanded(
                  child: Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                    Icon(icon, size: 18, color: ink),
                    const SizedBox(width: 10),
                    Expanded(
                        child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                          Text(name),
                          const SizedBox(height: 3),
                          Text(hint,
                              style: TextStyle(
                                  fontSize: 12, height: 1.4, color: sub)),
                        ]))
                  ])),
              const SizedBox(width: 6),
              action
            ]));
    final active = protected
        ? const Color(0xffc9f3e6)
        : dark
            ? Colors.white12
            : const Color(0xffeef0f4);
    final badgeInk = protected ? const Color(0xff105143) : sub;
    return DefaultTextStyle(
        style: TextStyle(
            fontFamily: win ? DeskKiteWindowsSessionStyle.font : kiteFontFamily,
            fontFamilyFallback:
                win ? DeskKiteWindowsSessionStyle.fallback : null,
            color: ink,
            fontSize: 14,
            height: 1.35),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
              child: Row(children: [
                const Expanded(child: Text('安全状态')),
                Container(
                    padding:
                        const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
                    decoration: BoxDecoration(
                        color: active, borderRadius: BorderRadius.circular(16)),
                    child: Row(mainAxisSize: MainAxisSize.min, children: [
                      Icon(
                          protected
                              ? Icons.verified_user_outlined
                              : Icons.shield_outlined,
                          size: 15,
                          color: badgeInk),
                      const SizedBox(width: 3),
                      Text(protected ? '已防护' : '未防护',
                          style: TextStyle(fontSize: 13, color: badgeInk))
                    ]))
              ])),
          line,
          Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: Column(children: [
                row(
                    Icons.visibility_off_outlined,
                    '防窥模式',
                    protected
                        ? '被控端屏幕已防护，遮挡屏幕内容'
                        : readOnly
                            ? '观看模式只读'
                            : modes.isEmpty
                                ? '对端不支持或未授权'
                                : '开启后遮挡被控端屏幕',
                    Container(
                        width: 108,
                        padding: const EdgeInsets.symmetric(horizontal: 9),
                        decoration: BoxDecoration(
                            border: Border.all(
                                color: dark
                                    ? Colors.white24
                                    : const Color(0xffdedfe3)),
                            borderRadius: BorderRadius.circular(4)),
                        child: DropdownButtonHideUnderline(
                            child: DropdownButton<int>(
                                isDense: true,
                                isExpanded: true,
                                borderRadius: BorderRadius.circular(8),
                                icon: const Icon(Icons.keyboard_arrow_down,
                                    size: 17),
                                style: DefaultTextStyle.of(context)
                                    .style
                                    .copyWith(fontSize: 13, color: ink),
                                value: selected,
                                items: [
                                  for (final e
                                      in ['关闭', ...modes].asMap().entries)
                                    DropdownMenuItem(
                                        value: e.key,
                                        child: Text(e.value,
                                            overflow: TextOverflow.ellipsis))
                                ],
                                onChanged: readOnly || onMode == null
                                    ? null
                                    : (i) {
                                        if (i != null && i != selected) {
                                          onMode!(i);
                                        }
                                      })))),
                line,
                row(
                    muted == true
                        ? Icons.volume_off_outlined
                        : Icons.volume_up_outlined,
                    '被控静音',
                    muteHint,
                    toggle(muted, onMute)),
                line,
                row(
                    Icons.lock_outline_rounded,
                    '自动锁屏',
                    readOnly
                        ? '观看模式只读'
                        : onLock == null
                            ? '对端不支持或未授权'
                            : '结束远控自动锁屏',
                    toggle(locked, onLock)),
              ])),
        ]));
  }
}
