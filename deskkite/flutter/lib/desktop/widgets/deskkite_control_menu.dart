import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'deskkite_windows_session_style.dart';
import 'deskkite_design.dart' show kiteFontFamily;

/// Geometry shared by commands, headings, separators and nested panels.
class DeskKiteControlMenu extends StatelessWidget {
  const DeskKiteControlMenu({super.key, required this.menuChildren});

  final List<Widget> menuChildren;
  static const _inset = 10.0;
  static const _slot = 20.0;
  static const _gap = 8.0;
  static const labelInset = _inset + _slot + _gap;
  static const _panelPadding = 8.0;

  static double _rowWidth(BuildContext context) =>
      (MediaQuery.sizeOf(context).width - 2 * (_panelPadding + 8)).clamp(
        0.0,
        248.0,
      );

  static List<Widget> _rows(BuildContext context, List<Widget> children) {
    final width = _rowWidth(context);
    return [for (final child in children) SizedBox(width: width, child: child)];
  }

  static MenuStyle panelStyle(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    return MenuStyle(
      backgroundColor: WidgetStatePropertyAll(
        dark ? const Color(0xFF2C3037) : const Color(0xFFF7F8FA),
      ),
      surfaceTintColor: const WidgetStatePropertyAll(Colors.transparent),
      padding: const WidgetStatePropertyAll(EdgeInsets.all(_panelPadding)),
      elevation: const WidgetStatePropertyAll(6),
      shape: WidgetStatePropertyAll(
        RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(12),
          side: BorderSide(
            color: dark ? Colors.white12 : const Color(0xFFD4D7DC),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final windows = DeskKiteWindowsSessionStyle.applies(context);
    final dark = theme.brightness == Brightness.dark;
    final ink = dark ? const Color(0xFFECEEF1) : const Color(0xFF25282D);
    final foreground = WidgetStateProperty.resolveWith<Color>(
      (states) =>
          states.contains(WidgetState.disabled) ? theme.disabledColor : ink,
    );
    final itemStyle = ButtonStyle(
      minimumSize: const WidgetStatePropertyAll(Size(0, 32)),
      padding: const WidgetStatePropertyAll(
        EdgeInsets.symmetric(horizontal: _inset),
      ),
      foregroundColor: foreground,
      iconColor: foreground,
      overlayColor: WidgetStateProperty.resolveWith((states) {
        if (states.contains(WidgetState.pressed)) {
          return dark ? Colors.white24 : const Color(0xFFD8E2EF);
        }
        if (states.contains(WidgetState.focused) ||
            states.contains(WidgetState.hovered)) {
          return dark ? Colors.white12 : const Color(0xFFE5EBF2);
        }
        return Colors.transparent;
      }),
      visualDensity: VisualDensity.standard,
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      alignment: AlignmentDirectional.centerStart,
      iconSize: const WidgetStatePropertyAll(18),
      textStyle: WidgetStatePropertyAll(
        TextStyle(
          fontFamily: kiteFontFamily,
          fontSize: 13,
          fontWeight: FontWeight.w400,
        ),
      ),
      shape: WidgetStatePropertyAll(
        RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
      ),
    );
    final panelWidth = _rowWidth(context) + 2 * _panelPadding;
    return Theme(
      data: theme.copyWith(
        menuButtonTheme: MenuButtonThemeData(style: itemStyle),
        menuTheme: MenuThemeData(
          style: panelStyle(context),
          submenuIcon: const WidgetStatePropertyAll(
            SizedBox.square(
              dimension: _slot,
              child: Icon(Icons.chevron_right, size: 16),
            ),
          ),
        ),
        dividerTheme: DividerThemeData(
          space: 9,
          thickness: 1,
          color: dark ? Colors.white12 : const Color(0xFFDEE1E5),
        ),
      ),
      child: MenuAnchor(
        style: panelStyle(context).copyWith(alignment: Alignment.bottomRight),
        alignmentOffset: Offset(-panelWidth, 6),
        menuChildren: _rows(context, menuChildren),
        builder: (context, controller, child) => SizedBox(
          height: 32,
          child: TextButton.icon(
            onPressed: () =>
                controller.isOpen ? controller.close() : controller.open(),
            style: windows
                ? DeskKiteWindowsSessionStyle.command(
                    context,
                    selected: controller.isOpen,
                  )
                : TextButton.styleFrom(
                    foregroundColor: dark
                        ? Colors.white
                        : const Color(0xFF50555D),
                    backgroundColor: controller.isOpen
                        ? (dark ? Colors.white12 : const Color(0x18000000))
                        : Colors.transparent,
                    textStyle: TextStyle(
                      fontFamily: kiteFontFamily,
                      fontSize: 13,
                      fontWeight: FontWeight.w500,
                    ),
                    padding: const EdgeInsets.symmetric(horizontal: 8),
                    minimumSize: const Size(0, 32),
                    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(10),
                    ),
                  ),
            icon: windows
                ? const Icon(DeskKiteWindowsSessionStyle.controls, size: 16)
                : const Icon(Icons.toggle_on_outlined, size: 17),
            label: const Text('控制中心'),
          ),
        ),
      ),
    );
  }
}

class _MenuLabel extends StatelessWidget {
  const _MenuLabel({required this.child, this.icon});
  final Widget child;
  final Widget? icon;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      SizedBox.square(
        dimension: DeskKiteControlMenu._slot,
        child: Center(child: icon),
      ),
      const SizedBox(width: DeskKiteControlMenu._gap),
      Expanded(
        child: Align(
          alignment: AlignmentDirectional.centerStart,
          child: DefaultTextStyle.merge(
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            child: child,
          ),
        ),
      ),
    ],
  );
}

class DeskKiteMenuAction extends StatelessWidget {
  const DeskKiteMenuAction({
    super.key,
    required this.child,
    this.icon,
    this.trailing,
    this.onPressed,
    this.closeOnActivate = true,
    this.requestFocusOnHover = true,
    this.foreground,
    this.checked,
  });
  final Widget child;
  final Widget? icon;
  final Widget? trailing;
  final VoidCallback? onPressed;
  final bool closeOnActivate;
  final bool requestFocusOnHover;
  final Color? foreground;
  final bool? checked;

  @override
  Widget build(BuildContext context) {
    final tint = foreground;
    final color = tint == null
        ? null
        : WidgetStateProperty.resolveWith<Color?>(
            (states) => states.contains(WidgetState.disabled)
                ? Theme.of(context).disabledColor
                : tint,
          );
    final action = MenuItemButton(
      onPressed: onPressed,
      requestFocusOnHover: requestFocusOnHover,
      closeOnActivate: closeOnActivate,
      overflowAxis: Axis.vertical,
      style: color == null
          ? null
          : ButtonStyle(iconColor: color, foregroundColor: color),
      trailingIcon: trailing == null
          ? null
          : ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: 32,
                maxWidth: math.min(
                  108.0,
                  DeskKiteControlMenu._rowWidth(context) * .4,
                ),
              ),
              child: trailing,
            ),
      child: _MenuLabel(
        icon: checked == true
            ? const Icon(Icons.check_rounded, size: 17)
            : icon,
        child: child,
      ),
    );
    return checked == null
        ? action
        : MergeSemantics(
            child: Semantics(checked: checked, child: action),
          );
  }
}

class DeskKiteMenuBranch extends StatelessWidget {
  const DeskKiteMenuBranch({
    super.key,
    required this.child,
    required this.menuChildren,
    this.icon,
    this.onOpen,
    this.onClose,
  });
  final Widget child;
  final Widget? icon;
  final List<Widget> menuChildren;
  final VoidCallback? onOpen;
  final VoidCallback? onClose;

  @override
  Widget build(BuildContext context) {
    const inset = DeskKiteControlMenu._panelPadding;
    final rowWidth = DeskKiteControlMenu._rowWidth(context);
    final panelWidth = rowWidth + 2 * inset;
    // MenuAnchor reuses alignmentOffset when it flips to the right. Reserve
    // the parent's padding on both sides so cascades meet at the panel edges.
    final left = -(panelWidth + 2 * inset) / math.max(1.0, rowWidth);
    return SubmenuButton(
      onOpen: onOpen,
      onClose: onClose,
      alignmentOffset: const Offset(inset, 0),
      menuStyle: DeskKiteControlMenu.panelStyle(
        context,
      ).copyWith(alignment: FractionalOffset(left, 0)),
      menuChildren: DeskKiteControlMenu._rows(context, menuChildren),
      child: _MenuLabel(icon: icon, child: child),
    );
  }
}

class DeskKiteMenuDivider extends StatelessWidget {
  const DeskKiteMenuDivider({super.key});

  @override
  Widget build(BuildContext context) => const Divider(
    indent: DeskKiteControlMenu.labelInset,
    endIndent: DeskKiteControlMenu._inset,
  );
}
