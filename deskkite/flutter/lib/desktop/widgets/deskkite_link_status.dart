import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'deskkite_windows_session_style.dart';
import 'deskkite_design.dart' show kiteFontFamily;

class DeskKiteSecurityBadge extends StatelessWidget {
  const DeskKiteSecurityBadge({
    super.key,
    required this.secure,
    required this.direct,
  });

  final bool secure;
  final bool direct;

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    return SizedBox.square(
      dimension: 16,
      child: Stack(
        alignment: Alignment.center,
        children: [
          Icon(
            Icons.shield_outlined,
            size: 16,
            color: dark ? Colors.white60 : const Color(0xFF858A91),
          ),
          Icon(
            secure
                ? (direct ? Icons.bolt_rounded : Icons.lock_rounded)
                : Icons.priority_high_rounded,
            size: secure && !direct ? 7 : 9,
            color: const Color(0xFFBF7F3B),
          ),
        ],
      ),
    );
  }
}

class DeskKiteLinkDetails {
  const DeskKiteLinkDetails({
    this.frameDelay,
    this.fps,
    this.bandwidth,
    this.loss,
    this.channel,
    this.peerIp,
    this.localIp,
    this.clientVersion,
    this.clientSystem,
    this.codecImplementation,
    this.codec,
    this.capture,
  });

  final String? frameDelay,
      fps,
      bandwidth,
      loss,
      channel,
      peerIp,
      localIp,
      clientVersion,
      clientSystem,
      codecImplementation,
      codec,
      capture;
}

class DeskKiteLinkStatus extends StatefulWidget {
  const DeskKiteLinkStatus({
    super.key,
    required this.connectedAt,
    required this.delayMs,
    this.details = const DeskKiteLinkDetails(),
  });

  final DateTime? connectedAt;
  final int? delayMs;
  final DeskKiteLinkDetails details;

  @override
  State<DeskKiteLinkStatus> createState() => _DeskKiteLinkStatusState();
}

class _DeskKiteLinkStatusState extends State<DeskKiteLinkStatus> {
  final _portal = OverlayPortalController();
  final _buttonFocus = FocusNode(debugLabel: '连接详情按钮');
  final _panelFocus = FocusNode(debugLabel: '连接详情面板');
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    _schedule();
  }

  @override
  void didUpdateWidget(DeskKiteLinkStatus oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.connectedAt != oldWidget.connectedAt) _schedule();
  }

  void _schedule() {
    _timer?.cancel();
    if (widget.connectedAt != null) {
      _timer = Timer.periodic(
        const Duration(seconds: 1),
        (_) => setState(() {}),
      );
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    _panelFocus.dispose();
    _buttonFocus.dispose();
    super.dispose();
  }

  void _close() {
    if (!_portal.isShowing) return;
    setState(_portal.hide);
    _buttonFocus.requestFocus();
  }

  void _toggle() {
    if (_portal.isShowing) {
      _close();
      return;
    }
    setState(_portal.show);
    _panelFocus.requestFocus();
  }

  KeyEventResult _handleKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    if (event.logicalKey == LogicalKeyboardKey.escape) {
      _close();
      return KeyEventResult.handled;
    }
    if (event.logicalKey == LogicalKeyboardKey.tab) {
      final reverse = HardwareKeyboard.instance.isShiftPressed;
      _close();
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        if (reverse) {
          _buttonFocus.previousFocus();
        } else {
          _buttonFocus.nextFocus();
        }
      });
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  Widget _buildOverlay(BuildContext context, OverlayChildLayoutInfo info) {
    final anchor = MatrixUtils.transformRect(
      info.childPaintTransform,
      Offset.zero & info.childSize,
    );
    final w = info.overlaySize.width;
    final h = info.overlaySize.height;
    final margin = math.min(8.0, w / 2);
    final width = math.min(280.0, w - 2 * margin);
    final left = (anchor.center.dx - width / 2)
        .clamp(margin, w - width - margin)
        .toDouble();
    final top = (anchor.bottom + 1).clamp(0.0, h).toDouble();
    final dark = Theme.of(context).brightness == Brightness.dark;
    return Stack(
      children: [
        Positioned.fill(
          child: ModalBarrier(
            color: Colors.transparent,
            dismissible: true,
            onDismiss: _close,
            semanticsLabel: '收起连接详情',
          ),
        ),
        Positioned(
          left: left,
          top: top,
          width: width,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxHeight: math.max(0, h - top - 8)),
            child: Focus(
              focusNode: _panelFocus,
              onKeyEvent: _handleKey,
              child: Listener(
                behavior: HitTestBehavior.opaque,
                child: Material(
                  elevation: 5,
                  shadowColor: Colors.black54,
                  color: dark ? const Color(0xFF292D34) : Colors.white,
                  shape: _BubbleShape(
                    anchor.center.dx - left,
                    dark ? Colors.white24 : const Color(0xFFD9DADD),
                  ),
                  clipBehavior: Clip.antiAlias,
                  child: Padding(
                    padding: const EdgeInsets.only(top: 6),
                    child: SingleChildScrollView(
                      primary: false,
                      child: _LinkDetailsBody(
                        details: widget.details,
                        delay: widget.delayMs,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    final windows = DeskKiteWindowsSessionStyle.applies(context);
    final foreground = windows
        ? DeskKiteWindowsSessionStyle.foreground(context)
        : dark
        ? Colors.white70
        : const Color(0xFF60656B);
    final started = widget.connectedAt;
    final seconds = started == null
        ? 0
        : DateTime.now().difference(started).inSeconds.clamp(0, 0x7fffffff);
    String two(int value) => value.toString().padLeft(2, '0');
    final time =
        '${two(seconds ~/ 3600)}:${two(seconds ~/ 60 % 60)}:${two(seconds % 60)}';
    final content = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        _SignalBars(delay: widget.delayMs),
        if (started != null) ...[
          const SizedBox(width: 8),
          Text(
            time,
            style: TextStyle(
              color: foreground,
              fontFamily: windows
                  ? DeskKiteWindowsSessionStyle.font
                  : kiteFontFamily,
              fontFamilyFallback: windows
                  ? DeskKiteWindowsSessionStyle.fallback
                  : null,
              fontSize: windows ? 12 : 11.5,
              letterSpacing: windows ? .2 : 1.15,
              fontWeight: FontWeight.w600,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ],
      ],
    );
    final open = _portal.isShowing;
    return OverlayPortal.overlayChildLayoutBuilder(
      controller: _portal,
      overlayChildBuilder: _buildOverlay,
      child: Semantics(
        button: true,
        expanded: open,
        label: '连接详情',
        value: started == null ? null : '连接时长 $time',
        child: windows
            ? Tooltip(
                message: open ? '' : '连接详情',
                excludeFromSemantics: true,
                child: TextButton(
                  focusNode: _buttonFocus,
                  onPressed: _toggle,
                  style: DeskKiteWindowsSessionStyle.command(
                    context,
                    selected: open,
                    iconOnly: started == null,
                  ),
                  child: ExcludeSemantics(child: content),
                ),
              )
            : Material(
                color: open
                    ? (dark ? Colors.white12 : const Color(0x14000000))
                    : Colors.transparent,
                borderRadius: BorderRadius.circular(5),
                child: InkWell(
                  focusNode: _buttonFocus,
                  onTap: _toggle,
                  borderRadius: BorderRadius.circular(5),
                  mouseCursor: SystemMouseCursors.click,
                  child: ExcludeSemantics(
                    child: SizedBox(
                      height: 28,
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 4),
                        child: content,
                      ),
                    ),
                  ),
                ),
              ),
      ),
    );
  }
}

class _SignalBars extends StatelessWidget {
  const _SignalBars({required this.delay, this.large = false});
  final int? delay;
  final bool large;

  @override
  Widget build(BuildContext context) {
    final lag = delay;
    final strength = lag == null
        ? 0
        : lag < 100
        ? 3
        : lag < 220
        ? 2
        : 1;
    final color = strength == 3
        ? const Color(0xFF46AD79)
        : const Color(0xFFC58942);
    return Row(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.end,
      children: [
        for (var i = 0; i < 3; i++)
          Container(
            width: large ? 3 : 2.1,
            height: large ? 7 + i * 4.5 : 5 + i * 3.0,
            margin: EdgeInsets.only(
              right: i == 2
                  ? 0
                  : large
                  ? 3
                  : 1.8,
            ),
            decoration: BoxDecoration(
              color: i < strength ? color : Theme.of(context).disabledColor,
              borderRadius: BorderRadius.circular(1.5),
            ),
          ),
      ],
    );
  }
}

class _LinkDetailsBody extends StatelessWidget {
  const _LinkDetailsBody({required this.details, required this.delay});
  final DeskKiteLinkDetails details;
  final int? delay;

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    final ink = dark ? const Color(0xFFEEF0F3) : const Color(0xFF111824);
    final muted = dark ? const Color(0xFFA7AEB8) : const Color(0xFF737980);
    final line = dark ? Colors.white12 : const Color(0xFFE7E8EB);
    final style = TextStyle(
      fontFamily: kiteFontFamily,
      fontSize: 12.5,
      height: 1.35,
      color: ink,
    );
    final groups = [
      [
        ('帧延时', details.frameDelay),
        ('帧率', details.fps),
        ('带宽占用', details.bandwidth),
        ('丢包率', details.loss),
      ],
      [
        ('加密通道', details.channel),
        ('被控端 IP', details.peerIp),
        ('控制端 IP', details.localIp),
        ('客户端版本', details.clientVersion),
        ('客户端系统', details.clientSystem),
      ],
      [
        ('编解码器', details.codecImplementation),
        ('编码模式', details.codec),
        ('采集方式', details.capture),
      ],
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 15),
          child: Row(
            children: [
              _SignalBars(delay: delay, large: true),
              const SizedBox(width: 12),
              Expanded(
                child: Text(
                  '网络延时: ${delay == null ? '未上报' : '$delay ms'}',
                  style: style.copyWith(
                    fontSize: 14,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
            ],
          ),
        ),
        Divider(height: 1, thickness: 1, color: line),
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 11, 16, 12),
          child: LayoutBuilder(
            builder: (context, box) {
              final labelWidth = math.min(100.0, box.maxWidth * .42);
              return Column(
                children: [
                  for (var i = 0; i < groups.length; i++) ...[
                    if (i > 0) Divider(height: 12, thickness: 1, color: line),
                    for (final (name, value) in groups[i])
                      ConstrainedBox(
                        constraints: const BoxConstraints(minHeight: 21),
                        child: Row(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            SizedBox(
                              width: labelWidth,
                              child: Text(
                                '$name：',
                                style: style.copyWith(color: muted),
                              ),
                            ),
                            Expanded(
                              child: Text(
                                value == null || value.trim().isEmpty
                                    ? '未上报'
                                    : value,
                                style: style,
                              ),
                            ),
                          ],
                        ),
                      ),
                  ],
                ],
              );
            },
          ),
        ),
      ],
    );
  }
}

class _BubbleShape extends ShapeBorder {
  const _BubbleShape(this.tipX, this.line);
  final double tipX;
  final Color line;
  @override
  EdgeInsetsGeometry get dimensions => EdgeInsets.zero;
  @override
  ShapeBorder scale(double t) => this;
  @override
  Path getOuterPath(Rect rect, {TextDirection? textDirection}) {
    final inset = math.min(12.0, rect.width / 2);
    final tip = (rect.left + tipX)
        .clamp(rect.left + inset, rect.right - inset)
        .toDouble();
    final top = rect.top + math.min(6.0, rect.height);
    final body = Path()
      ..addRRect(
        RRect.fromRectAndRadius(
          Rect.fromLTRB(rect.left, top, rect.right, rect.bottom),
          const Radius.circular(8),
        ),
      );
    final arrow = Path()
      ..moveTo(tip - 7, top + 1)
      ..lineTo(tip, rect.top)
      ..lineTo(tip + 7, top + 1)
      ..close();
    return Path.combine(PathOperation.union, body, arrow);
  }

  @override
  Path getInnerPath(Rect rect, {TextDirection? textDirection}) =>
      getOuterPath(rect, textDirection: textDirection);
  @override
  void paint(Canvas canvas, Rect rect, {TextDirection? textDirection}) {
    canvas.drawPath(
      getOuterPath(rect, textDirection: textDirection),
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = .8
        ..color = line,
    );
  }
}
