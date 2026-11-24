import 'package:flutter/material.dart';

/// Shared spacing for the session menu and all of its nested controls.
class DeskKiteControlMenu extends StatelessWidget {
  const DeskKiteControlMenu({super.key, required this.menuChildren});
  final List<Widget> menuChildren;

  static MenuStyle panelStyle(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    return MenuStyle(
      backgroundColor: MaterialStatePropertyAll(
          dark ? const Color(0xFF2C3037) : const Color(0xFFF0F1F3)),
      surfaceTintColor: const MaterialStatePropertyAll(Colors.transparent),
      padding: const MaterialStatePropertyAll(EdgeInsets.all(8)),
      elevation: const MaterialStatePropertyAll(8),
      shape: MaterialStatePropertyAll(RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(12),
        side: BorderSide(color: dark ? Colors.white12 : const Color(0xFFD4D7DC)),
      )),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dark = theme.brightness == Brightness.dark;
    final buttonStyle = ButtonStyle(
      minimumSize: const MaterialStatePropertyAll(Size(0, 28)),
      padding: const MaterialStatePropertyAll(EdgeInsets.symmetric(horizontal: 10)),
      overlayColor: const MaterialStatePropertyAll(Color(0xFF087FFF)),
      foregroundColor: MaterialStateProperty.resolveWith((states) =>
        states.contains(MaterialState.hovered) || states.contains(MaterialState.focused)
          ? Colors.white : (states.contains(MaterialState.disabled)
            ? (dark ? Colors.white38 : Colors.black38)
            : (dark ? const Color(0xFFECEEF1) : const Color(0xFF25282D)))),
      iconColor: MaterialStateProperty.resolveWith((states) =>
        states.contains(MaterialState.hovered) || states.contains(MaterialState.focused)
          ? Colors.white : (states.contains(MaterialState.disabled)
            ? (dark ? Colors.white38 : Colors.black38)
            : (dark ? const Color(0xFFECEEF1) : const Color(0xFF25282D)))),
      visualDensity: VisualDensity.standard,
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      alignment: Alignment.centerLeft,
      iconSize: const MaterialStatePropertyAll(18),
      textStyle: const MaterialStatePropertyAll(TextStyle(
        fontFamily: 'PingFang SC', fontSize: 13, fontWeight: FontWeight.w400)),
      shape: MaterialStatePropertyAll(RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(6))),
    );
    return Theme(data: theme.copyWith(
      menuButtonTheme: MenuButtonThemeData(style: buttonStyle),
      menuTheme: MenuThemeData(style: panelStyle(context),
        submenuIcon: const MaterialStatePropertyAll(Icon(Icons.chevron_right, size: 18))),
      dividerTheme: DividerThemeData(space: 12, thickness: 1,
        color: dark ? Colors.white12 : const Color(0xFFD4D7DC)),
    ), child: MenuAnchor(
      style: panelStyle(context).copyWith(alignment: Alignment.bottomRight),
      alignmentOffset: const Offset(-264, 6),
      menuChildren: menuChildren.map((child) => SizedBox(width: 248, child: child)).toList(),
      builder: (context, controller, child) => SizedBox(height: 32,
        child: TextButton.icon(
          onPressed: () => controller.isOpen ? controller.close() : controller.open(),
          style: TextButton.styleFrom(
            foregroundColor: dark ? Colors.white : const Color(0xFF50555D),
            backgroundColor: dark ? const Color(0xFF414650) : const Color(0xFFBFC3C8),
            textStyle: const TextStyle(fontFamily: 'PingFang SC', fontSize: 13,
              fontWeight: FontWeight.w500),
            padding: const EdgeInsets.symmetric(horizontal: 12),
            minimumSize: const Size(112, 32),
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
          ),
          icon: const Icon(Icons.tune_rounded, size: 18),
          label: const Text('控制中心'),
        )),
    ));
  }
}
