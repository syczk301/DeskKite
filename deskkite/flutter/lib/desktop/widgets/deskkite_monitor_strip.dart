import 'package:flutter/material.dart';

import 'deskkite_windows_session_style.dart';
import 'deskkite_design.dart' show kiteFontFamily;

class DeskKiteMonitorStrip extends StatefulWidget {
  const DeskKiteMonitorStrip({
    super.key,
    required this.labels,
    required this.resolutions,
    required this.selected,
    required this.onSelected,
  }) : assert(labels.length == resolutions.length);

  static const double tabWidth = 232;
  final List<String> labels;
  final List<String> resolutions;
  final int selected;
  final ValueChanged<int> onSelected;

  @override
  State<DeskKiteMonitorStrip> createState() => _DeskKiteMonitorStripState();
}

class _DeskKiteMonitorStripState extends State<DeskKiteMonitorStrip> {
  final _scroll = ScrollController(keepScrollOffset: false);
  (double, int, int)? _lastLayout;
  int? _hovered;
  int? _focused;

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _revealSelected() {
    if (!mounted || !_scroll.hasClients) return;
    final index = widget.selected;
    if (index < 0 || index >= widget.labels.length) return;
    final position = _scroll.position;
    final start = index * DeskKiteMonitorStrip.tabWidth;
    final end = start + DeskKiteMonitorStrip.tabWidth;
    // A viewport narrower than one tab should expose the icon and model first.
    final minOffset = (end - position.viewportDimension).clamp(0.0, start);
    final offset = position.pixels
        .clamp(minOffset, start)
        .clamp(position.minScrollExtent, position.maxScrollExtent)
        .toDouble();
    if (offset != position.pixels) _scroll.jumpTo(offset);
  }

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    final windows = DeskKiteWindowsSessionStyle.applies(context);
    final duration = MediaQuery.disableAnimationsOf(context)
        ? Duration.zero
        : const Duration(milliseconds: 140);
    final textColor = windows
        ? DeskKiteWindowsSessionStyle.foreground(context)
        : dark
        ? Colors.white70
        : const Color(0xFF565A5F);
    final titleStyle = TextStyle(
      fontFamily: windows ? DeskKiteWindowsSessionStyle.font : kiteFontFamily,
      fontFamilyFallback: windows ? DeskKiteWindowsSessionStyle.fallback : null,
      fontSize: 13,
      fontWeight: FontWeight.w500,
      color: textColor,
    );
    final hintStyle = titleStyle.copyWith(
      fontSize: 11,
      fontWeight: FontWeight.w400,
    );
    final strip = SingleChildScrollView(
      controller: _scroll,
      scrollDirection: Axis.horizontal,
      child: Row(
        children: List.generate(widget.labels.length, (i) {
          final selected = widget.selected == i;
          final highlighted = i == _hovered || i == _focused;
          final activeColor = dark ? const Color(0xFF414650) : Colors.white;
          final hoverColor = windows
              ? DeskKiteWindowsSessionStyle.hover(context)
              : dark
              ? Colors.white12
              : const Color(0x55FFFFFF);
          final label = widget.labels[i];
          final resolution = widget.resolutions[i];
          final description = resolution.isEmpty ? label : '$label，$resolution';
          void activate() => widget.onSelected(i);
          return Semantics(
            button: true,
            selected: selected,
            label: description,
            child: SizedBox(
              width: DeskKiteMonitorStrip.tabWidth,
              height: 40,
              child: Stack(
                fit: StackFit.expand,
                children: [
                  if (windows)
                    Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 2,
                        vertical: 4,
                      ),
                      child: AnimatedContainer(
                        duration: duration,
                        curve: Curves.easeOut,
                        decoration: BoxDecoration(
                          color: selected
                              ? activeColor
                              : highlighted
                              ? hoverColor
                              : Colors.transparent,
                          borderRadius: BorderRadius.circular(4),
                          border: Border.all(
                            color: _focused == i
                                ? textColor
                                : Colors.transparent,
                          ),
                        ),
                        alignment: Alignment.bottomCenter,
                        child: selected
                            ? Container(
                                width: 16,
                                height: 3,
                                decoration: BoxDecoration(
                                  color: DeskKiteWindowsSessionStyle.accent(
                                    context,
                                  ),
                                  borderRadius: BorderRadius.circular(2),
                                ),
                              )
                            : null,
                      ),
                    )
                  else
                    ClipPath(
                      clipper: const _MonitorTabClipper(),
                      child: AnimatedContainer(
                        duration: duration,
                        curve: Curves.easeOut,
                        color: selected
                            ? activeColor
                            : highlighted
                            ? hoverColor
                            : Colors.transparent,
                      ),
                    ),
                  Material(
                    type: MaterialType.transparency,
                    child: InkWell(
                      splashFactory: NoSplash.splashFactory,
                      highlightColor: windows
                          ? textColor.withAlpha(24)
                          : Colors.transparent,
                      borderRadius: windows ? BorderRadius.circular(4) : null,
                      hoverColor: Colors.transparent,
                      focusColor: Colors.transparent,
                      mouseCursor: SystemMouseCursors.click,
                      onHover: (over) => setState(() {
                        if (over) {
                          _hovered = i;
                        } else if (_hovered == i) {
                          _hovered = null;
                        }
                      }),
                      onFocusChange: (focused) => setState(() {
                        if (focused) {
                          _focused = i;
                        } else if (_focused == i) {
                          _focused = null;
                        }
                      }),
                      onTap: activate,
                      child: ExcludeSemantics(
                        child: Padding(
                          padding: const EdgeInsets.symmetric(horizontal: 17),
                          child: Row(
                            children: [
                              if (windows)
                                Icon(
                                  DeskKiteWindowsSessionStyle.monitor,
                                  size: 16,
                                  color: textColor,
                                )
                              else
                                Container(
                                  width: 15,
                                  height: 11,
                                  decoration: BoxDecoration(
                                    borderRadius: BorderRadius.circular(2),
                                    border: Border.all(
                                      color: textColor,
                                      width: 1.3,
                                    ),
                                  ),
                                ),
                              const SizedBox(width: 8),
                              Expanded(
                                child: LayoutBuilder(
                                  builder: (context, constraints) {
                                    final direction = Directionality.of(
                                      context,
                                    );
                                    final scale = MediaQuery.textScalerOf(
                                      context,
                                    );
                                    double widthOf(
                                      String text,
                                      TextStyle style,
                                    ) => TextPainter.computeWidth(
                                      text: TextSpan(text: text, style: style),
                                      textDirection: direction,
                                      textScaler: scale,
                                      maxLines: 1,
                                    );
                                    final title = Text(
                                      label,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: titleStyle,
                                    );
                                    // Preserve the monitor model in full before reserving room for its resolution.
                                    if (resolution.isEmpty ||
                                        widthOf(label, titleStyle) +
                                                8 +
                                                widthOf(resolution, hintStyle) >
                                            constraints.maxWidth) {
                                      return Tooltip(
                                        message: description,
                                        excludeFromSemantics: true,
                                        waitDuration: const Duration(
                                          milliseconds: 650,
                                        ),
                                        child: Align(
                                          alignment:
                                              AlignmentDirectional.centerStart,
                                          child: title,
                                        ),
                                      );
                                    }
                                    return Row(
                                      children: [
                                        Expanded(child: title),
                                        const SizedBox(width: 8),
                                        AnimatedOpacity(
                                          opacity: highlighted ? 1 : 0,
                                          duration: duration,
                                          child: Text(
                                            resolution,
                                            maxLines: 1,
                                            style: hintStyle,
                                          ),
                                        ),
                                      ],
                                    );
                                  },
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          );
        }),
      ),
    );
    return SizedBox(
      height: 40,
      child: LayoutBuilder(
        builder: (context, bounds) {
          final layout = (
            bounds.maxWidth,
            widget.selected,
            widget.labels.length,
          );
          if (layout != _lastLayout) {
            _lastLayout = layout;
            WidgetsBinding.instance.addPostFrameCallback(
              (_) => _revealSelected(),
            );
          }
          return strip;
        },
      ),
    );
  }
}

class _MonitorTabClipper extends CustomClipper<Path> {
  const _MonitorTabClipper();

  @override
  Path getClip(Size size) {
    const inset = 5.0;
    const crown = 10.0;
    const foot = 8.0;
    final w = size.width;
    final h = size.height;
    return Path()
      ..moveTo(0, h)
      ..quadraticBezierTo(foot, h, foot, h - foot)
      ..lineTo(foot, inset + crown)
      ..quadraticBezierTo(foot, inset, foot + crown, inset)
      ..lineTo(w - foot - crown, inset)
      ..quadraticBezierTo(w - foot, inset, w - foot, inset + crown)
      ..lineTo(w - foot, h - foot)
      ..quadraticBezierTo(w - foot, h, w, h)
      ..close();
  }

  @override
  bool shouldReclip(_MonitorTabClipper oldClipper) => false;
}
