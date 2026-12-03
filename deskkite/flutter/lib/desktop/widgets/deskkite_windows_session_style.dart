import 'package:flutter/material.dart';

/// WinUI styling for commands inside the remote-session content area.
class DeskKiteWindowsSessionStyle {
  static bool applies(BuildContext context) =>
      Theme.of(context).platform == TargetPlatform.windows;
  static const font = 'Segoe UI Variable';
  static const fallback = ['Segoe UI', 'Microsoft YaHei UI'];
  static const _iconFallback = ['Segoe MDL2 Assets'];
  static const add = IconData(
    0xe710,
    fontFamily: 'Segoe Fluent Icons',
    fontFamilyFallback: _iconFallback,
  );
  static const monitor = IconData(
    0xe7f4,
    fontFamily: 'Segoe Fluent Icons',
    fontFamilyFallback: _iconFallback,
  );
  static const controls = IconData(
    0xe713,
    fontFamily: 'Segoe Fluent Icons',
    fontFamilyFallback: _iconFallback,
  );

  static Color foreground(BuildContext context) =>
      Theme.of(context).brightness == Brightness.dark
      ? const Color(0xFFF4F4F4)
      : const Color(0xFF1A1A1A);
  static Color hover(BuildContext context) =>
      Theme.of(context).brightness == Brightness.dark
      ? const Color(0x16FFFFFF)
      : const Color(0x0E000000);
  static Color accent(BuildContext context) =>
      Theme.of(context).brightness == Brightness.dark
      ? const Color(0xFF60CDFF)
      : const Color(0xFF0067C0);
  static ButtonStyle command(
    BuildContext context, {
    bool selected = false,
    bool iconOnly = false,
  }) {
    final ink = foreground(context);
    return ButtonStyle(
      minimumSize: const WidgetStatePropertyAll(Size(32, 32)),
      maximumSize: const WidgetStatePropertyAll(Size(double.infinity, 32)),
      padding: WidgetStatePropertyAll(
        EdgeInsets.symmetric(horizontal: iconOnly ? 0 : 8),
      ),
      textStyle: const WidgetStatePropertyAll(
        TextStyle(
          fontFamily: font,
          fontFamilyFallback: fallback,
          fontSize: 13,
          fontWeight: FontWeight.w400,
          letterSpacing: 0,
        ),
      ),
      shape: WidgetStatePropertyAll(
        RoundedRectangleBorder(borderRadius: BorderRadius.circular(4)),
      ),
      foregroundColor: WidgetStatePropertyAll(ink),
      backgroundColor: WidgetStatePropertyAll(
        selected ? hover(context) : Colors.transparent,
      ),
      overlayColor: WidgetStateProperty.resolveWith((states) {
        if (states.contains(WidgetState.pressed)) return ink.withAlpha(28);
        if (states.contains(WidgetState.hovered)) return hover(context);
        return Colors.transparent;
      }),
      side: WidgetStateProperty.resolveWith(
        (states) => BorderSide(
          color: states.contains(WidgetState.focused)
              ? ink
              : Colors.transparent,
          width: 1.5,
        ),
      ),
      iconSize: const WidgetStatePropertyAll(16),
      visualDensity: VisualDensity.standard,
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      splashFactory: NoSplash.splashFactory,
    );
  }
}
