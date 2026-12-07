import 'deskkite_wallpaper.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'deskkite_design.dart';

class DeskLinkDeviceHub extends StatelessWidget {
  const DeskLinkDeviceHub(
      {super.key,
      required this.title,
      required this.status,
      required this.input,
      required this.peers,
      required this.browseOnly,
      required this.onConnect,
      required this.onWatch,
      required this.onFiles,
      required this.onTerminal,
      required this.onTunnel,
      this.personalDevice = false,
      this.deviceId = '',
      this.localIdentity});
  final String title;
  final Widget status, input, peers;
  final Widget? localIdentity;
  final bool browseOnly, personalDevice;
  final String deviceId;
  final VoidCallback onConnect, onWatch, onFiles, onTerminal, onTunnel;

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    final actions = <(IconData, String, VoidCallback)>[
      (Icons.folder_open_outlined, '文件传输', onFiles),
      personalDevice ? (Icons.visibility_outlined, '观看模式', onWatch)
          : (Icons.desktop_windows_outlined, '远程桌面', onConnect),
      (Icons.terminal_outlined, '终端', onTerminal),
      (Icons.settings_ethernet_outlined, '端口映射', onTunnel),
    ];
    final tools = LayoutBuilder(builder: (context, constraints) {
      final columns = constraints.maxWidth < 520 ? 2 : 4;
      return Wrap(children: List.generate(actions.length, (index) {
        final action = actions[index];
        return SizedBox(
          width: constraints.maxWidth / columns,
          height: 56,
          child: DecoratedBox(
            decoration: BoxDecoration(border: Border(
              left: index % columns == 0 ? BorderSide.none
                  : BorderSide(color: Theme.of(context).dividerColor),
              top: index < columns ? BorderSide.none
                  : BorderSide(color: Theme.of(context).dividerColor),
            )),
            child: TextButton.icon(
              onPressed: action.$3,
              style: TextButton.styleFrom(
                foregroundColor: dark ? Colors.white : const Color(0xFF292C32),
                shape: const RoundedRectangleBorder(),
                padding: const EdgeInsets.symmetric(horizontal: 8),
              ),
              icon: Icon(action.$1, size: 20),
              label: Text(action.$2, style: const TextStyle(fontSize: 13)),
            ),
          ),
        );
      }));
    });
    final deviceActions = LayoutBuilder(builder: (context, bounds) {
      final compact = bounds.maxWidth < 490;
      return Row(children: [
        for (final action in actions)
          Expanded(child: Tooltip(message: action.$2, child: InkWell(
            onTap: action.$3,
            child: SizedBox(height: compact ? 62 : 52, child: Flex(
              direction: compact ? Axis.vertical : Axis.horizontal,
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                Icon(action.$1, size: 18),
                SizedBox(width: compact ? 0 : 7, height: compact ? 4 : 0),
                Text(action.$2, style: TextStyle(fontSize: compact ? 11 : 13)),
              ],
            )),
          ))),
        const SizedBox(height: 22, child: VerticalDivider(width: 1)),
        PopupMenuButton<String>(
          tooltip: '更多操作', icon: const Icon(Icons.more_horiz),
          itemBuilder: (_) => const [
            PopupMenuItem(value: 'copy', child: Text('复制设备 ID')),
          ],
          onSelected: (_) async {
            await Clipboard.setData(ClipboardData(text: deviceId));
            if (context.mounted) ScaffoldMessenger.of(context).showSnackBar(
              const SnackBar(content: Text('已复制设备 ID')));
          },
        ),
      ]);
    });
    return Column(children: [
      KitePageHeader(title,
          subtitle: personalDevice ? '我的设备 · ID $deviceId' : null),
      Expanded(child: LayoutBuilder(builder: (context, constraints) {
        final inset = constraints.maxWidth < 640 ? 20.0 : 28.0;
        if (browseOnly)
          return Padding(
              padding: EdgeInsets.fromLTRB(inset, 24, inset, 16),
              child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text('从最近连接、收藏和局域网设备中查找电脑。',
                        style: TextStyle(
                            fontSize: 13, color: Theme.of(context).hintColor)),
                    const SizedBox(height: 18),
                    Expanded(child: peers),
                  ]));
        return SingleChildScrollView(
            child: Padding(
                padding: EdgeInsets.fromLTRB(inset, 28, inset, 28),
                child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (personalDevice) ...[
                        Container(
                            clipBehavior: Clip.antiAlias,
                            decoration: BoxDecoration(
                                borderRadius: BorderRadius.circular(8),
                                border: Border.all(
                                    color: Theme.of(context).dividerColor)),
                            child: Column(children: [
                              _DeviceCover(deviceId: deviceId, onConnect: onConnect),
                              SizedBox(
                                  width: double.infinity,
                                  child: ColoredBox(
                                      color: dark
                                          ? const Color(0xFF292D34)
                                          : const Color(0xFFF8F9FA),
                                      child: deviceActions)),
                            ])),
                        const SizedBox(height: 16),
                        Row(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Icon(Icons.lock_outline,
                                  size: 17, color: Theme.of(context).hintColor),
                              const SizedBox(width: 8),
                              Expanded(
                                  child: Text('连接时会验证访问权限；设备是否可用，以实际连接结果为准。',
                                      style: TextStyle(
                                          fontSize: 12,
                                          height: 1.5,
                                          color: Theme.of(context).hintColor))),
                            ]),
                      ] else ...[
                        if (localIdentity != null) ...[
                          KitePanel(
                              padding: EdgeInsets.zero,
                              child: ExpansionTile(
                                title: const Text('本设备',
                                    style: TextStyle(
                                        fontSize: 16,
                                        fontWeight: FontWeight.w500)),
                                subtitle: const Text('需要他人协助？展开查看本机 ID 与连接信息。',
                                    style: TextStyle(fontSize: 12)),
                                leading: const Icon(Icons.desktop_mac_outlined,
                                    color: kiteBlue),
                                childrenPadding:
                                    const EdgeInsets.fromLTRB(16, 0, 16, 18),
                                children: [
                                  Align(
                                      alignment: Alignment.centerLeft,
                                      child: SizedBox(
                                          width: 320, child: localIdentity))
                                ],
                              )),
                          const SizedBox(height: 16),
                        ],
                        KitePanel(
                            child: Column(
                                crossAxisAlignment: CrossAxisAlignment.stretch,
                                children: [
                              const Text('连接另一台设备',
                                  style: TextStyle(
                                      fontSize: 17,
                                      fontWeight: FontWeight.w500)),
                              const SizedBox(height: 8),
                              Text('输入对方的设备 ID，按提示完成验证后开始协助。',
                                  style: TextStyle(
                                      fontSize: 12,
                                      height: 1.5,
                                      color: Theme.of(context).hintColor)),
                              const SizedBox(height: 18),
                              const Divider(),
                              const SizedBox(height: 16),
                              input,
                              const SizedBox(height: 14),
                              tools,
                            ])),
                      ],
                    ])));
      })),
      DecoratedBox(
          decoration: BoxDecoration(
              border: Border(
                  top: BorderSide(color: Theme.of(context).dividerColor))),
          child: status),
    ]);
  }
}

class _DeviceCover extends StatefulWidget {
  const _DeviceCover({required this.deviceId, required this.onConnect});
  final String deviceId;
  final VoidCallback onConnect;

  @override
  State<_DeviceCover> createState() => _DeviceCoverState();
}

class _DeviceCoverState extends State<_DeviceCover> {
  bool hovered = false;

  @override
  Widget build(BuildContext context) {
    final active = hovered && !MediaQuery.disableAnimationsOf(context);
    const duration = Duration(milliseconds: 200);
    return AspectRatio(
      aspectRatio: 2.5,
      child: ClipRect(child: Stack(fit: StackFit.expand, children: [
        AnimatedScale(
          scale: active ? 1.035 : 1,
          duration: duration,
          curve: Curves.easeOutCubic,
          child: DeviceWallpaper(key: ValueKey(widget.deviceId), id: widget.deviceId),
        ),
        AnimatedPositioned(
          left: 12, right: 12, bottom: active ? 16 : 12,
          duration: duration, curve: Curves.easeOutCubic,
          child: ExcludeSemantics(child: Text('点击画面进入桌面',
            textAlign: TextAlign.center,
            style: TextStyle(fontFamily: kiteFontFamily, fontSize: 13,
              fontWeight: FontWeight.w500, color: Colors.white,
              shadows: [Shadow(color: Colors.black87,
                offset: Offset(0, 1), blurRadius: 4)]))),
        ),
        Material(type: MaterialType.transparency,
          child: Semantics(label: '进入桌面', button: true,
            child: InkWell(onTap: widget.onConnect,
              onHover: (value) => setState(() => hovered = value),
              hoverColor: Colors.transparent, mouseCursor: SystemMouseCursors.click))),
      ])),
    );
  }
}
