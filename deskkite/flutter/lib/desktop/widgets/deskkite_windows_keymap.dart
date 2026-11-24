import 'package:flutter/material.dart';

class DeskKiteWindowsKeymap extends StatefulWidget {
  const DeskKiteWindowsKeymap({super.key, required this.read, required this.write});
  final String Function(String) read;
  final Future<void> Function(String, String) write;
  @override
  State<DeskKiteWindowsKeymap> createState() => _DeskKiteWindowsKeymapState();
}

class _DeskKiteWindowsKeymapState extends State<DeskKiteWindowsKeymap> {
  static const rows = [
    ('command', 'Command (⌘) 键', 'ctrl'),
    ('option', 'Option (⌥) 键', 'alt'),
    ('control', 'Control (⌃) 键', 'win'),
    ('delete', 'Delete 键', 'backspace'),
    ('forward-delete', 'Fn + Delete 键', 'delete'),
  ];
  static const labels = {'ctrl': 'Ctrl', 'alt': 'Alt', 'win': 'Win',
    'backspace': 'Backspace', 'delete': 'Delete'};
  bool saving = false;

  Future<void> save(List<(String, String)> values) async {
    setState(() => saving = true);
    try {
      for (final value in values) {
        await widget.write('deskkite-win-key-${value.$1}', value.$2);
      }
    } catch (_) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: Text('按键映射保存失败，请重试')));
      }
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  @override
  Widget build(BuildContext context) => Column(crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      const Text('远控 Windows 设备时，将本地按键自动映射为 Windows 对应按键。',
        style: TextStyle(fontSize: 13, color: Colors.grey)),
      const SizedBox(height: 12),
      Container(decoration: BoxDecoration(
        color: Theme.of(context).brightness == Brightness.dark
            ? const Color(0xFF292D34) : const Color(0xFFF8F9FA),
        border: Border.all(color: Theme.of(context).dividerColor),
        borderRadius: BorderRadius.circular(10)),
        child: Column(children: [
          for (final row in rows) ...[
            Padding(padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
              child: Row(children: [
                Expanded(child: Text(row.$2, style: const TextStyle(fontSize: 14))),
                DropdownButtonHideUnderline(child: DropdownButton<String>(
                  key: ValueKey(row.$1),
                  value: (() {
                    final stored = widget.read('deskkite-win-key-${row.$1}');
                    final allowed = row.$3 == 'backspace' || row.$3 == 'delete'
                        ? ['backspace', 'delete'] : ['ctrl', 'alt', 'win'];
                    return allowed.contains(stored) ? stored : row.$3;
                  })(),
                  borderRadius: BorderRadius.circular(8),
                  items: (row.$3 == 'backspace' || row.$3 == 'delete'
                      ? ['backspace', 'delete'] : ['ctrl', 'alt', 'win'])
                    .map((value) => DropdownMenuItem(value: value, child: Text(labels[value]!))).toList(),
                  onChanged: saving ? null : (value) {
                    if (value != null) save([(row.$1, value)]);
                  },
                )),
              ])),
            const Divider(height: 1, indent: 16, endIndent: 16),
          ],
          Align(alignment: Alignment.centerRight, child: Padding(
            padding: const EdgeInsets.all(12),
            child: TextButton(onPressed: saving ? null : () => save(
              rows.map((row) => (row.$1, row.$3)).toList()),
              child: const Text('还原默认按键映射')))),
        ])),
    ]);
}
