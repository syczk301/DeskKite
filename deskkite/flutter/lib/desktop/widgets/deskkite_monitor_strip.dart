import 'package:flutter/material.dart';

/// Display selectors backed by the current session's display list.
class DeskKiteMonitorStrip extends StatelessWidget {
  const DeskKiteMonitorStrip({super.key, required this.labels,
    required this.tooltips, required this.selected, required this.onSelected});
  final List<String> labels, tooltips;
  final int selected;
  final ValueChanged<int> onSelected;

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    return SizedBox(height: 40, child: SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      child: Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: List.generate(labels.length, (i) => Tooltip(
        message: tooltips[i],
        child: Padding(padding: const EdgeInsets.only(left: 4, top: 6),
          child: Material(
            color: selected == i ? (dark ? const Color(0xFF414650) : Colors.white)
                : Colors.transparent,
            borderRadius: const BorderRadius.vertical(top: Radius.circular(12)),
            child: InkWell(
              borderRadius: const BorderRadius.vertical(top: Radius.circular(12)),
              onTap: () => onSelected(i),
              child: SizedBox(width: 208,
                child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
                  Icon(Icons.desktop_windows_outlined, size: 18,
                    color: dark ? Colors.white70 : const Color(0xFF60656C)),
                  const SizedBox(width: 10),
                  Text(labels[i], style: TextStyle(fontFamily: 'PingFang SC',
                    fontSize: 14, fontWeight: FontWeight.w500,
                    color: dark ? Colors.white : const Color(0xFF50555D))),
                ]),
              ),
            ),
          ),
        ),
      ))),
    ));
  }
}
