import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:window_manager/window_manager.dart';

String get kiteFontFamily => defaultTargetPlatform == TargetPlatform.windows
    ? 'Microsoft YaHei UI' : 'PingFang SC';

TextTheme _kiteTextTheme(TextTheme source) {
  final text = source.apply(fontFamily: kiteFontFamily);
  TextStyle style(TextStyle? base, double size, FontWeight weight) =>
      (base ?? const TextStyle()).copyWith(
        fontFamily: kiteFontFamily, fontSize: size, fontWeight: weight,
        letterSpacing: 0, height: 1.4,
      );
  return text.copyWith(
    displayLarge: style(text.displayLarge, 32, FontWeight.w600),
    displayMedium: style(text.displayMedium, 28, FontWeight.w600),
    displaySmall: style(text.displaySmall, 24, FontWeight.w600),
    headlineLarge: style(text.headlineLarge, 22, FontWeight.w600),
    headlineMedium: style(text.headlineMedium, 20, FontWeight.w600),
    headlineSmall: style(text.headlineSmall, 18, FontWeight.w600),
    titleLarge: style(text.titleLarge, 17, FontWeight.w600),
    titleMedium: style(text.titleMedium, 15, FontWeight.w400),
    titleSmall: style(text.titleSmall, 14, FontWeight.w400),
    bodyLarge: style(text.bodyLarge, 14, FontWeight.w400),
    bodyMedium: style(text.bodyMedium, 13, FontWeight.w400),
    bodySmall: style(text.bodySmall, 12, FontWeight.w400),
    labelLarge: style(text.labelLarge, 14, FontWeight.w400),
    labelMedium: style(text.labelMedium, 13, FontWeight.w500),
    labelSmall: style(text.labelSmall, 11, FontWeight.w400),
  );
}

const kiteBlue = Color(0xFF347FFF);

ThemeData deskKiteTheme(ThemeData base) {
  final dark = base.brightness == Brightness.dark;
  final surface = dark ? const Color(0xFF202329) : Colors.white;
  final panel = dark ? const Color(0xFF292D34) : const Color(0xFFF8F9FA);
  final line = dark ? const Color(0xFF3B414A) : const Color(0xFFE5E7EB);
  final shape = RoundedRectangleBorder(borderRadius: BorderRadius.circular(8));
  return base.copyWith(
    textTheme: _kiteTextTheme(base.textTheme),
    primaryTextTheme: _kiteTextTheme(base.primaryTextTheme),
    primaryColor: kiteBlue,
    hintColor: dark ? const Color(0xFFAAB2C0) : const Color(0xFF68717E),
    scaffoldBackgroundColor: surface,
    dividerColor: line,
    colorScheme: base.colorScheme.copyWith(
        primary: kiteBlue,
        onPrimary: Colors.white,
        surface: surface,
        surfaceContainerHighest: panel,
        outline: line),
    cardTheme: CardThemeData(
        color: panel,
        elevation: 0,
        margin: EdgeInsets.zero,
        shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(8),
            side: BorderSide(color: line))),
    dialogTheme: DialogThemeData(
        backgroundColor: surface,
        surfaceTintColor: Colors.transparent,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(14)),
        titleTextStyle: TextStyle(
            fontFamily: kiteFontFamily,
            fontSize: 17,
            letterSpacing: 0,
            height: 1.4,
            fontWeight: FontWeight.w600,
            color: dark ? Colors.white : const Color(0xFF25282D))),
    filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(
            backgroundColor: kiteBlue,
            foregroundColor: Colors.white,
            shape: shape,
            minimumSize: const Size(88, 36),
            padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 12))),
    elevatedButtonTheme: ElevatedButtonThemeData(
        style: ElevatedButton.styleFrom(
            elevation: 0,
            shape: shape,
            padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 12))),
    outlinedButtonTheme: OutlinedButtonThemeData(
        style: OutlinedButton.styleFrom(
            foregroundColor: dark ? Colors.white : const Color(0xFF343840),
            shape: shape,
            side: BorderSide(color: line))),
    textButtonTheme:
        TextButtonThemeData(style: TextButton.styleFrom(shape: shape)),
    inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: surface,
        isDense: true,
        contentPadding:
            const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
        border: OutlineInputBorder(
            borderRadius: BorderRadius.circular(7),
            borderSide: BorderSide(color: line)),
        enabledBorder: OutlineInputBorder(
            borderRadius: BorderRadius.circular(7),
            borderSide: BorderSide(color: line)),
        focusedBorder: OutlineInputBorder(
            borderRadius: BorderRadius.circular(7),
            borderSide: const BorderSide(color: kiteBlue, width: 1.5))),
    popupMenuTheme: PopupMenuThemeData(
        color: surface,
        surfaceTintColor: Colors.transparent,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(9))),
  );
}

class KitePageHeader extends StatelessWidget {
  const KitePageHeader(this.title, {super.key, this.trailing, this.subtitle});
  final String title;
  final String? subtitle;
  final Widget? trailing;
  @override
  Widget build(BuildContext context) => Container(
      height: 64,
      padding: const EdgeInsets.symmetric(horizontal: 28),
      decoration: BoxDecoration(
          border: Border(
              bottom: BorderSide(color: Theme.of(context).dividerColor))),
      child: Row(children: [
        Expanded(
            child: DragToMoveArea(child: Column(
                mainAxisAlignment: MainAxisAlignment.center,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
              Text(title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                      fontSize: 17, fontWeight: FontWeight.w600)),
              if (subtitle != null)
                Text(subtitle!,
                    style: TextStyle(
                        fontSize: 12, color: Theme.of(context).hintColor)),
            ]))),
        if (trailing != null) trailing!
      ]));
}

class KitePanel extends StatelessWidget {
  const KitePanel(
      {super.key,
      required this.child,
      this.padding = const EdgeInsets.all(20)});
  final Widget child;
  final EdgeInsetsGeometry padding;
  @override
  Widget build(BuildContext context) =>
      Card(child: Padding(padding: padding, child: child));
}

class KiteSettingsFrame extends StatelessWidget {
  const KiteSettingsFrame(
      {super.key,
      required this.labels,
      required this.icons,
      required this.selected,
      required this.onSelected,
      this.onBack,
      required this.child});
  final List<String> labels;
  final List<IconData> icons;
  final int selected;
  final ValueChanged<int> onSelected;
  final VoidCallback? onBack;
  final Widget child;
  @override
  Widget build(BuildContext context) {
    final tabs = List.generate(
        labels.length,
        (i) => Padding(
              padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 8),
              child: Material(
                color: selected == i
                    ? kiteBlue.withValues(alpha: .09)
                    : Colors.transparent,
                borderRadius: BorderRadius.circular(9),
                child: InkWell(
                  borderRadius: BorderRadius.circular(9),
                  onTap: () => onSelected(i),
                  child: SizedBox(
                      width: 72,
                      height: 56,
                      child: Column(
                          mainAxisAlignment: MainAxisAlignment.center,
                          children: [
                            Icon(icons[i],
                                size: 22,
                                color: selected == i
                                    ? kiteBlue
                                    : Theme.of(context).hintColor),
                            const SizedBox(height: 5),
                            Text(labels[i],
                                style: TextStyle(
                                    fontSize: 13,
                                    fontWeight: selected == i
                                        ? FontWeight.w500
                                        : FontWeight.w400,
                                    color: selected == i ? kiteBlue : null)),
                          ])),
                ),
              ),
            ));
    return Column(children: [
      KitePageHeader('设置', subtitle: '连接、显示与安全偏好',
        trailing: onBack == null ? null : TextButton.icon(
          onPressed: onBack, icon: const Icon(Icons.arrow_back, size: 18),
          label: const Text('返回设备'),
        )),
      Container(
          height: 76,
          decoration: BoxDecoration(
              border: Border(
                  bottom: BorderSide(color: Theme.of(context).dividerColor))),
          child: Center(
              child: SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  child: Row(mainAxisSize: MainAxisSize.min, children: tabs)))),
      Expanded(
          child: Align(
              alignment: Alignment.topCenter,
              child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 800),
                  child: child))),
    ]);
  }
}
