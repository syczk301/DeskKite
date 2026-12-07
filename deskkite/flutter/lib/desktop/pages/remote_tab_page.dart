import 'dart:convert';
import '../widgets/deskkite_windows_session_style.dart';
import '../widgets/deskkite_monitor_strip.dart';
import '../widgets/deskkite_link_status.dart';
import '../widgets/deskkite_security.dart';
import '../../common/widgets/toolbar.dart' show toolbarPrivacyMode;
import '../../models/model.dart' show FFI;
import 'dart:async';
import 'dart:ui' as ui;

import 'package:desktop_multi_window/desktop_multi_window.dart';
import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/shared_state.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/models/input_model.dart';
import 'package:flutter_hbb/models/state_model.dart';
import 'package:flutter_hbb/desktop/pages/remote_page.dart';
import 'package:flutter_hbb/desktop/widgets/remote_toolbar.dart';
import 'package:flutter_hbb/desktop/widgets/tabbar_widget.dart';
import 'package:flutter_hbb/desktop/widgets/material_mod_popup_menu.dart'
    as mod_menu;
import 'package:flutter_hbb/desktop/widgets/popup_menu.dart';
import 'package:flutter_hbb/utils/multi_window_manager.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:get/get.dart';
import 'package:bot_toast/bot_toast.dart';

import '../../common/widgets/dialog.dart';
import '../../models/platform_model.dart';

class _MenuTheme {
  static const Color blueColor = MyTheme.button;
  // kMinInteractiveDimension
  static const double height = 20.0;
  static const double dividerHeight = 12.0;
}

class ConnectionTabPage extends StatefulWidget {
  final Map<String, dynamic> params;

  const ConnectionTabPage({Key? key, required this.params}) : super(key: key);

  @override
  State<ConnectionTabPage> createState() => _ConnectionTabPageState(params);
}

class _ConnectionTabPageState extends State<ConnectionTabPage> {
  final tabController =
      Get.put(DesktopTabController(tabType: DesktopTabType.remoteScreen));
  final contentKey = UniqueKey();
  static const IconData selectedIcon = Icons.desktop_windows_sharp;
  static const IconData unselectedIcon = Icons.desktop_windows_outlined;

  String? peerId;
  bool _isScreenRectSet = false;
  int? _display;

  var connectionMap = RxList<Widget>.empty(growable: true);

  _ConnectionTabPageState(Map<String, dynamic> params) {
    RemoteCountState.init();
    peerId = params['id'];
    final sessionId = params['session_id'];
    final tabWindowId = params['tab_window_id'];
    final display = params['display'];
    final displays = params['displays'];
    final screenRect = parseParamScreenRect(params);
    _isScreenRectSet = screenRect != null;
    _display = display as int?;
    tryMoveToScreenAndSetFullscreen(screenRect);
    if (peerId != null) {
      ConnectionTypeState.init(peerId!);
      tabController.onSelected = (id) {
        final remotePage = tabController.widget(id);
        if (remotePage is RemotePage) {
          final ffi = remotePage.ffi;
          bind.setCurSessionId(sessionId: ffi.sessionId);
        }
        WindowController.fromWindowId(params['windowId'])
            .setTitle(getWindowNameWithId(id));
        UnreadChatCountState.find(id).value = 0;
      };
      tabController.add(TabInfo(
        key: peerId!,
        label: peerId!,
        selectedIcon: selectedIcon,
        unselectedIcon: unselectedIcon,
        onTabCloseButton: () async {
          if (await desktopTryShowTabAuditDialogCloseCancelled(
            id: peerId!,
            tabController: tabController,
          )) {
            return;
          }
          tabController.closeBy(peerId!);
        },
        page: RemotePage(
          key: ValueKey(peerId),
          id: peerId!,
          sessionId: sessionId == null ? null : SessionID(sessionId),
          tabWindowId: tabWindowId,
          display: display,
          displays: displays?.cast<int>(),
          password: params['password'],
          loginMethod: params['loginMethod'] ?? '',
          toolbarState: ToolbarState(),
          tabController: tabController,
          switchUuid: params['switch_uuid'],
          forceRelay: params['forceRelay'],
          isSharedPassword: params['isSharedPassword'],
        ),
      ));
      _update_remote_count();
    }
    tabController.onRemoved = (_, id) => onRemoveId(id);
    rustDeskWinManager.setMethodHandler(_remoteMethodHandler);
  }

  @override
  void initState() {
    super.initState();
    if (isMacOS && appName == 'DeskKite') {
      unawaited(kMacOSPermChannel.invokeMethod<void>('configureDeskKiteRemoteTitlebar'));
    }

    if (!_isScreenRectSet) {
      Future.delayed(Duration.zero, () {
        restoreWindowPosition(
          WindowType.RemoteDesktop,
          windowId: windowId(),
          peerId: tabController.state.value.tabs.isEmpty
              ? null
              : tabController.state.value.tabs[0].key,
          display: _display,
        );
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final child = Scaffold(
      backgroundColor: Theme.of(context).colorScheme.background,
      body: DesktopTab(
        controller: tabController,
        onWindowCloseButton: handleWindowCloseButton,
        afterTabs: appName == 'DeskKite'
            ? _DeskKiteSessionDisplays(controller: tabController) : null,
        tail: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            _RelativeMouseModeHint(tabController: tabController),
            if (appName == 'DeskKite')
              _DeskKiteSessionControlCenter(controller: tabController)
            else const AddButton(),
          ],
        ),
        selectedBorderColor: appName == 'DeskKite' ? null : MyTheme.accent,
        selectedTabBackgroundColor: appName == 'DeskKite' ? Colors.transparent : null,
        pageViewBuilder: (pageView) => pageView,
        labelGetter: DesktopTab.tablabelGetter,
        tabBuilder: (key, icon, label, themeConf) => Obx(() {
          final connectionType = ConnectionTypeState.find(key);
          if (!connectionType.isValid()) {
            return Row(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                if (appName != 'DeskKite') icon,
                label,
              ],
            );
          } else {
            bool secure =
                connectionType.secure.value == ConnectionType.strSecure;
            bool direct =
                connectionType.direct.value == ConnectionType.strDirect;
            String msgConn = getConnectionText(
                secure, direct, connectionType.stream_type.value);
            var msgFingerprint = '${translate('Fingerprint')}:\n';
            var fingerprint = FingerprintState.find(key).value;
            if (fingerprint.isEmpty) {
              fingerprint = 'N/A';
            }
            if (fingerprint.length > 5 * 8) {
              var first = fingerprint.substring(0, 39);
              var second = fingerprint.substring(40);
              msgFingerprint += '$first\n$second';
            } else {
              msgFingerprint += fingerprint;
            }

            final tab = Row(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                if (appName == 'DeskKite') label else icon,
                Tooltip(
                  message: '$msgConn\n$msgFingerprint',
                  child: appName == 'DeskKite'
                      ? Padding(padding: const EdgeInsets.only(left: 3),
                          child: DeskKiteSecurityButton(
                            key: ValueKey(key),
                            child: DeskKiteSecurityBadge(secure: secure, direct: direct),
                            panel: (_) {
                              final page = tabController.state.value.tabs
                                  .firstWhereOrNull((tab) => tab.key == key)?.page;
                              if (page is! RemotePage || !ConnectionTypeState.find(key).isValid()) {
                                return const SizedBox.shrink();
                              }
                              return _SessionSecurity(ffi: page.ffi, id: key,
                                  watchOnly: page.watchOnly);
                            },
                          ))
                      : SvgPicture.asset(
                          'assets/${connectionType.secure.value}${connectionType.direct.value}.svg',
                          width: themeConf.iconSize,
                          height: themeConf.iconSize,
                        ).paddingOnly(right: 5),
                ),
                if (appName != 'DeskKite') label,
                unreadMessageCountBuilder(UnreadChatCountState.find(key))
                    .marginOnly(left: 4),
              ],
            );

            return Listener(
              onPointerDown: (e) {
                if (e.kind != ui.PointerDeviceKind.mouse) {
                  return;
                }
                final remotePage = tabController.state.value.tabs
                    .firstWhere((tab) => tab.key == key)
                    .page as RemotePage;
                if (remotePage.ffi.ffiModel.pi.isSet.isTrue && e.buttons == 2) {
                  showRightMenu(
                    (CancelFunc cancelFunc) {
                      return _tabMenuBuilder(key, cancelFunc);
                    },
                    target: e.position,
                  );
                }
              },
              child: tab,
            );
          }
        }),
      ),
    );
    final tabWidget = isLinux
        ? buildVirtualWindowFrame(context, child)
        : workaroundWindowBorder(
            context,
            Obx(() => Container(
                  decoration: BoxDecoration(
                    border: Border.all(
                        color: MyTheme.color(context).border!,
                        width: stateGlobal.windowBorderWidth.value),
                  ),
                  child: child,
                )));
    return isMacOS || useWindowsSystemTitleBar
        ? tabWidget
        : Obx(() => SubWindowDragToResizeArea(
              key: contentKey,
              child: tabWidget,
              // Specially configured for a better resize area and remote control.
              childPadding: kDragToResizeAreaPadding,
              resizeEdgeSize: stateGlobal.resizeEdgeSize.value,
              enableResizeEdges: subWindowManagerEnableResizeEdges,
              windowId: stateGlobal.windowId,
            ));
  }

  // Note: Some dup code to ../widgets/remote_toolbar
  Widget _tabMenuBuilder(String key, CancelFunc cancelFunc) {
    final List<MenuEntryBase<String>> menu = [];
    const EdgeInsets padding = EdgeInsets.only(left: 8.0, right: 5.0);
    final remotePage = tabController.state.value.tabs
        .firstWhere((tab) => tab.key == key)
        .page as RemotePage;
    if (remotePage.watchOnly) return const SizedBox.shrink();
    final ffi = remotePage.ffi;
    final pi = ffi.ffiModel.pi;
    final perms = ffi.ffiModel.permissions;
    final sessionId = ffi.sessionId;
    final toolbarState = remotePage.toolbarState;
    menu.addAll([
      MenuEntryButton<String>(
        childBuilder: (TextStyle? style) => Obx(() => Text(
              translate(
                  toolbarState.hide.isTrue ? 'Show Toolbar' : 'Hide Toolbar'),
              style: style,
            )),
        proc: () {
          toolbarState.switchHide(sessionId);
          cancelFunc();
        },
        padding: padding,
      ),
    ]);

    if (tabController.state.value.tabs.length > 1) {
      final splitAction = MenuEntryButton<String>(
        childBuilder: (TextStyle? style) => Text(
          translate('Move tab to new window'),
          style: style,
        ),
        proc: () async {
          await DesktopMultiWindow.invokeMethod(
              kMainWindowId,
              kWindowEventMoveTabToNewWindow,
              '${windowId()},$key,$sessionId,RemoteDesktop');
          cancelFunc();
        },
        padding: padding,
      );
      menu.insert(1, splitAction);
    }

    if (perms['restart'] != false &&
        (pi.platform == kPeerPlatformLinux ||
            pi.platform == kPeerPlatformWindows ||
            pi.platform == kPeerPlatformMacOS)) {
      menu.add(MenuEntryButton<String>(
        childBuilder: (TextStyle? style) => Text(
          translate('Restart remote device'),
          style: style,
        ),
        proc: () => showRestartRemoteDevice(
            pi, peerId ?? '', sessionId, ffi.dialogManager),
        padding: padding,
        dismissOnClicked: true,
        dismissCallback: cancelFunc,
      ));
    }

    if (perms['keyboard'] != false && !ffi.ffiModel.viewOnly) {
      menu.add(RemoteMenuEntry.insertLock(sessionId, padding,
          dismissFunc: cancelFunc));

      if (pi.platform == kPeerPlatformLinux || pi.sasEnabled) {
        menu.add(RemoteMenuEntry.insertCtrlAltDel(sessionId, padding,
            dismissFunc: cancelFunc));
      }
    }

    menu.addAll([
      MenuEntryDivider<String>(),
      MenuEntryButton<String>(
        childBuilder: (TextStyle? style) => Text(
          translate('Copy Fingerprint'),
          style: style,
        ),
        proc: () => onCopyFingerprint(FingerprintState.find(key).value),
        padding: padding,
        dismissOnClicked: true,
        dismissCallback: cancelFunc,
      ),
      MenuEntryButton<String>(
        childBuilder: (TextStyle? style) => Text(
          translate('Close'),
          style: style,
        ),
        proc: () async {
          if (await desktopTryShowTabAuditDialogCloseCancelled(
            id: key,
            tabController: tabController,
          )) {
            return;
          }
          tabController.closeBy(key);
          cancelFunc();
        },
        padding: padding,
      )
    ]);

    return mod_menu.PopupMenu<String>(
      items: menu
          .map((entry) => entry.build(
              context,
              const MenuConfig(
                commonColor: _MenuTheme.blueColor,
                height: _MenuTheme.height,
                dividerHeight: _MenuTheme.dividerHeight,
              )))
          .expand((i) => i)
          .toList(),
    );
  }

  void onRemoveId(String id) async {
    if (tabController.state.value.tabs.isEmpty) {
      // Keep calling until the window status is hidden.
      //
      // Workaround for Windows:
      // If you click other buttons and close in msgbox within a very short period of time, the close may fail.
      // `await WindowController.fromWindowId(windowId()).close();`.
      Future<void> loopCloseWindow() async {
        int c = 0;
        final windowController = WindowController.fromWindowId(windowId());
        while (c < 20 &&
            tabController.state.value.tabs.isEmpty &&
            (!await windowController.isHidden())) {
          await windowController.close();
          await Future.delayed(Duration(milliseconds: 100));
          c++;
        }
      }

      loopCloseWindow();
    }
    ConnectionTypeState.delete(id);
    // Clean up relative mouse mode state for this peer.
    stateGlobal.relativeMouseModeState.remove(id);
    _update_remote_count();
  }

  int windowId() {
    return widget.params["windowId"];
  }

  Future<bool> handleWindowCloseButton() async {
    final connLength = tabController.length;
    if (appName == 'DeskKite' && connLength > 0) {
      if (!await confirmDeskKiteRemoteExit(tabController)) return false;
      tabController.clear();
      return true;
    }
    if (connLength == 1) {
      if (await desktopTryShowTabAuditDialogCloseCancelled(
        id: tabController.state.value.tabs[0].key,
        tabController: tabController,
      )) {
        return false;
      }
    }
    if (connLength <= 1) {
      tabController.clear();
      return true;
    } else {
      final bool res;
      if (!option2bool(kOptionEnableConfirmClosingTabs,
          bind.mainGetLocalOption(key: kOptionEnableConfirmClosingTabs))) {
        res = true;
      } else {
        res = await closeConfirmDialog();
      }
      if (res) {
        tabController.clear();
      }
      return res;
    }
  }

  _update_remote_count() =>
      RemoteCountState.find().value = tabController.length;

  Future<dynamic> _remoteMethodHandler(call, fromWindowId) async {
    debugPrint(
        "[Remote Page] call ${call.method} with args ${call.arguments} from window $fromWindowId");

    dynamic returnValue;
    // for simplify, just replace connectionId
    if (call.method == kWindowEventNewRemoteDesktop) {
      final args = jsonDecode(call.arguments);
      final id = args['id'];
      final switchUuid = args['switch_uuid'];
      final sessionId = args['session_id'];
      final tabWindowId = args['tab_window_id'];
      final display = args['display'];
      final displays = args['displays'];
      final screenRect = parseParamScreenRect(args);
      final prePeerCount = tabController.length;
      Future.delayed(Duration.zero, () async {
        if (stateGlobal.fullscreen.isTrue) {
          await WindowController.fromWindowId(windowId()).setFullscreen(false);
          stateGlobal.setFullscreen(false, procWnd: false);
        }
        await setNewConnectWindowFrame(windowId(), id!, prePeerCount,
            WindowType.RemoteDesktop, display, screenRect);
        Future.delayed(Duration(milliseconds: isWindows ? 100 : 0), () async {
          await windowOnTop(windowId());
        });
      });
      ConnectionTypeState.init(id);
      tabController.add(TabInfo(
        key: id,
        label: id,
        selectedIcon: selectedIcon,
        unselectedIcon: unselectedIcon,
        onTabCloseButton: () async {
          if (await desktopTryShowTabAuditDialogCloseCancelled(
            id: id,
            tabController: tabController,
          )) {
            return;
          }
          tabController.closeBy(id);
        },
        page: RemotePage(
          key: ValueKey(id),
          id: id,
          sessionId: sessionId == null ? null : SessionID(sessionId),
          tabWindowId: tabWindowId,
          display: display,
          displays: displays?.cast<int>(),
          password: args['password'],
          loginMethod: args['loginMethod'] ?? '',
          toolbarState: ToolbarState(),
          tabController: tabController,
          switchUuid: switchUuid,
          forceRelay: args['forceRelay'],
          isSharedPassword: args['isSharedPassword'],
        ),
      ));
    } else if (call.method == kWindowDisableGrabKeyboard) {
      // ???
    } else if (call.method == "onDestroy") {
      tabController.clear();
    } else if (call.method == kWindowActionRebuild) {
      reloadCurrentWindow();
    } else if (call.method == kWindowEventActiveSession) {
      final jumpOk = tabController.jumpToByKey(call.arguments);
      if (jumpOk) {
        windowOnTop(windowId());
      }
      return jumpOk;
    } else if (call.method == kWindowEventActiveDisplaySession) {
      final args = jsonDecode(call.arguments);
      final id = args['id'];
      final display = args['display'];
      final jumpOk = tabController.jumpToByKeyAndDisplay(id, display);
      if (jumpOk) {
        windowOnTop(windowId());
      }
      return jumpOk;
    } else if (call.method == kWindowEventGetRemoteList) {
      return tabController.state.value.tabs
          .map((e) => e.key)
          .toList()
          .join(',');
    } else if (call.method == kWindowEventGetSessionIdList) {
      return tabController.state.value.tabs
          .map((e) => '${e.key},${(e.page as RemotePage).ffi.sessionId}')
          .toList()
          .join(';');
    } else if (call.method == kWindowEventGetCachedSessionData) {
      // Ready to show new window and close old tab.
      final args = jsonDecode(call.arguments);
      final id = args['id'];
      final close = args['close'];
      RemotePage? remotePage;
      try {
        remotePage = tabController.state.value.tabs
            .firstWhere((tab) => tab.key == id)
            .page as RemotePage;
        returnValue = remotePage.ffi.ffiModel.cachedPeerData.toString();
      } catch (e) {
        debugPrint('Failed to get cached session data: $e');
      }
      if (close && returnValue != null && remotePage != null) {
        remotePage.releaseMacOSInputForTabTransfer();
        closeSessionOnDispose[id] = false;
        tabController.closeBy(id);
      }
    } else if (call.method == kWindowEventRemoteWindowCoords) {
      final remotePage =
          tabController.state.value.selectedTabInfo.page as RemotePage;
      final ffi = remotePage.ffi;
      final displayRect = ffi.ffiModel.displaysRect();
      if (displayRect != null) {
        final wc = WindowController.fromWindowId(windowId());
        Rect? frame;
        try {
          frame = await wc.getFrame();
        } catch (e) {
          debugPrint(
              "Failed to get frame of window $windowId, it may be hidden");
        }
        if (frame != null) {
          ffi.cursorModel.moveLocal(0, 0);
          final coords = RemoteWindowCoords(
              frame,
              CanvasCoords.fromCanvasModel(ffi.canvasModel),
              CursorCoords.fromCursorModel(ffi.cursorModel),
              displayRect);
          returnValue = jsonEncode(coords.toJson());
        }
      }
    } else if (call.method == kWindowEventSetFullscreen) {
      stateGlobal.setFullscreen(call.arguments == 'true');
    }
    _update_remote_count();
    return returnValue;
  }
}

/// A widget that displays a hint in the tab bar when relative mouse mode is active.
/// This helps users remember how to exit relative mouse mode.
class _RelativeMouseModeHint extends StatelessWidget {
  final DesktopTabController tabController;

  const _RelativeMouseModeHint({Key? key, required this.tabController})
      : super(key: key);

  @override
  Widget build(BuildContext context) {
    return Obx(() {
      // Check if there are any tabs
      if (tabController.state.value.tabs.isEmpty) {
        return const SizedBox.shrink();
      }

      // Get current selected tab's RemotePage
      final selectedTabInfo = tabController.state.value.selectedTabInfo;
      if (selectedTabInfo.page is! RemotePage) {
        return const SizedBox.shrink();
      }

      final remotePage = selectedTabInfo.page as RemotePage;
      final String peerId = remotePage.id;

      // Use global state to check relative mouse mode (synced from InputModel).
      // This avoids timing issues with FFI registration.
      final isRelativeMouseMode =
          stateGlobal.relativeMouseModeState[peerId] ?? false;

      if (!isRelativeMouseMode) {
        return const SizedBox.shrink();
      }

      return Container(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
        margin: const EdgeInsets.only(right: 8),
        decoration: BoxDecoration(
          color: Colors.orange.withOpacity(0.2),
          borderRadius: BorderRadius.circular(4),
          border: Border.all(color: Colors.orange.withOpacity(0.5)),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              Icons.mouse,
              size: 14,
              color: Colors.orange[700],
            ),
            const SizedBox(width: 4),
            Text(
              translate(
                  'rel-mouse-exit-{${isMacOS ? "Cmd+G" : "Ctrl+Alt"}}-tip'),
              style: TextStyle(
                fontSize: 11,
                color: Colors.orange[700],
              ),
            ),
          ],
        ),
      );
    });
  }
}

class _DeskKiteSessionDisplays extends StatelessWidget {
  const _DeskKiteSessionDisplays({required this.controller});
  final DesktopTabController controller;

  @override
  Widget build(BuildContext context) => Obx(() {
    final tabs = controller.state.value.tabs;
    if (tabs.isEmpty) return const SizedBox.shrink();
    final page = controller.state.value.selectedTabInfo.page;
    if (page is! RemotePage) return const SizedBox.shrink();
    if (page.watchOnly) return const SizedBox.shrink();
    // Session state is not available until the connection has initialized.
    if (!ConnectionTypeState.find(page.id).isValid()) {
      return const SizedBox.shrink();
    }
    final ffi = page.ffi;
    return AnimatedBuilder(animation: ffi.ffiModel, builder: (context, child) {
      final pi = ffi.ffiModel.pi;
      if (pi.displays.isEmpty) return const SizedBox.shrink();
      return LayoutBuilder(builder: (context, bounds) {
        final windows = DeskKiteWindowsSessionStyle.applies(context);
        final showAdd = bounds.maxWidth >= 170;
        final showStatus = bounds.maxWidth >= 350;
        return Row(mainAxisSize: MainAxisSize.min, children: [
          Flexible(child: SizedBox(
            width: pi.displays.length * DeskKiteMonitorStrip.tabWidth,
            child: Obx(() => DeskKiteMonitorStrip(
              labels: List.generate(pi.displays.length, (i) {
                final model = pi.monitorName(i);
                final d = pi.displays[i];
                final detail = model.isNotEmpty ? model :
                    (d.width > 0 && d.height > 0 ? '${d.width} × ${d.height}' : '');
                return detail.isEmpty ? '显示屏 ${i + 1}' : '显示屏 ${i + 1} ($detail)';
              }),
              resolutions: List.generate(pi.displays.length, (i) {
                final d = pi.displays[i];
                return pi.monitorName(i).isEmpty || d.width <= 0 || d.height <= 0
                    ? '' : '${d.width} × ${d.height}';
              }),
              selected: CurrentDisplayState.find(page.id).value,
              onSelected: (i) {
                if (CurrentDisplayState.find(page.id).value == i) return;
                if (pi.isSupportMultiDisplay &&
                    bind.sessionGetDisplaysAsIndividualWindows(sessionId: ffi.sessionId) == 'Y') {
                  openMonitorInNewTabOrWindow(i, ffi.id, pi);
                } else {
                  openMonitorInTheSameTab(i, ffi, pi, updateCursorPos: true);
                }
              },
            )),
          )),
          if (showAdd)
            IconButton(
              tooltip: translate('New Connection'),
              icon: windows ? const Icon(DeskKiteWindowsSessionStyle.add, size: 16) : const Icon(Icons.add_rounded, size: 20),
              style: windows ? DeskKiteWindowsSessionStyle.command(context, iconOnly: true) : IconButton.styleFrom(
                minimumSize: const Size(32, 32),
                padding: EdgeInsets.zero,
                tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                foregroundColor: Theme.of(context).brightness == Brightness.dark
                    ? Colors.white70 : const Color(0xFF5A5F64),
              ),
              onPressed: () => rustDeskWinManager.call(WindowType.Main, kWindowMainWindowOnTop, ''),
            ),
          if (showStatus)
            Padding(padding: const EdgeInsets.only(left: 9, right: 8),
              child: ListenableBuilder(listenable: ffi.qualityMonitorModel, builder: (context, _) {
                final model = ffi.ffiModel;
                final connection = model.cachedPeerData;
                final quality = ffi.qualityMonitorModel.data;
                final link = quality.link;
                final delay = int.tryParse(quality.delay ?? '');
                final hostIp = pi.platformAdditions['deskkite_peer_ip'];
                final display = pi.currentDisplay;
                return DeskKiteLinkStatus(
                  key: ValueKey(ffi.sessionId),
                  connectedAt: model.connectedAt,
                  delayMs: model.connectedAt != null && delay != null && delay >= 0 ? delay : null,
                  details: DeskKiteLinkDetails(
                    frameDelay: link.frameDelay(display),
                    fps: link.fps(display),
                    bandwidth: link.bandwidth,
                    loss: link.probeLoss ?? (pi.platformAdditions['deskkite_loss_probe'] == 1 && link.hasWebRtcRoute ? '正在采样' : '此连接无探测数据'),
                    channel: model.connectedAt == null ? null : getConnectionText(
                        connection.secure, connection.direct, connection.streamType),
                    peerIp: link.hasWebRtcRoute ? (link.routePeerIp ?? (hostIp is String ? hostIp : null)) : ((connection.peerIp ?? '').isNotEmpty ? connection.peerIp : (hostIp is String ? hostIp : null)),
                    localIp: link.hasWebRtcRoute ? link.routeLocalIp : connection.localIp,
                    clientVersion: version.isEmpty ? null : 'DeskKite v$version',
                    clientSystem: desktopSystemVersion,
                    codecImplementation: link.codecImplementation(display),
                    codec: quality.codecFormat,
                    capture: link.capture(display),
                  ),
                );
              })),
        ]);
      });
    });
  });
}

class _DeskKiteSessionControlCenter extends StatelessWidget {
  const _DeskKiteSessionControlCenter({required this.controller});
  final DesktopTabController controller;
  @override
  Widget build(BuildContext context) => Obx(() {
    if (controller.state.value.tabs.isEmpty) return const SizedBox.shrink();
    final page = controller.state.value.selectedTabInfo.page;
    if (page is! RemotePage || !ConnectionTypeState.find(page.id).isValid()) {
      return const SizedBox.shrink();
    }
    if (page.watchOnly) return const Padding(
      padding: EdgeInsets.symmetric(horizontal: 16), child: Text('观看模式 · 只读'));
    return Padding(padding: const EdgeInsets.symmetric(horizontal: 8),
      child: DeskKiteControlCenter(key: ValueKey(page.id), id: page.id,
        ffi: page.ffi, state: page.toolbarState));
  });
}

class _SessionSecurity extends StatefulWidget {
  const _SessionSecurity({required this.ffi, required this.id, required this.watchOnly});
  final FFI ffi;
  final String id;
  final bool watchOnly;

  @override
  State<_SessionSecurity> createState() => _SessionSecurityState();
}

class _SessionSecurityState extends State<_SessionSecurity> {
  Timer? timeout;
  bool failed = false;
  FFI get ffi => widget.ffi;
  bool get readOnly => widget.watchOnly || ffi.ffiModel.viewOnly;
  bool get canMute => !readOnly && ffi.ffiModel.keyboard &&
      ffi.ffiModel.permissions['audio'] != false &&
      ffi.ffiModel.pi.platformAdditions['deskkite_output_mute'] == 1;

  @override
  void initState() {
    super.initState();
    if (canMute) sendMute('query');
  }

  void sendMute(String action) {
    if (!canMute) return;
    final info = ffi.ffiModel.pi.platformAdditions;
    info.remove('deskkite_output_state');
    failed = false;
    timeout?.cancel();
    timeout = Timer(const Duration(seconds: 4), () {
      if (mounted && info['deskkite_output_state'] == null) {
        setState(() => failed = true);
      }
    });
    bind.sessionToggleOption(sessionId: ffi.sessionId, value: 'deskkite-output-$action');
  }

  @override
  void dispose() {
    timeout?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: ffi.ffiModel,
    builder: (context, _) => Obx(() {
      final model = ffi.ffiModel;
      final pi = model.pi;
      final privacy = PrivacyModeState.find(widget.id);
      final active = privacy.value.isNotEmpty;
      final supported = (pi.features.privacyMode && model.keyboard) || active;
      final entries = toolbarPrivacyMode(privacy, context, widget.id, ffi);
      if (!supported) entries.clear();
      final implementations = pi.platformAdditions[kPlatformAdditionsSupportedPrivacyModeImpl];
      final modes = List.generate(entries.length, (i) {
        final key = implementations is List && i < implementations.length
            ? implementations[i][0] : '';
        if (key == 'privacy_mode_impl_virtual_display') return '虚拟显示器';
        return pi.platform == kPeerPlatformMacOS ? '隐私黑屏' : '隐私屏保';
      });
      final index = entries.indexWhere((e) => e.value);
      final canLock = !readOnly && model.keyboard && !model.isPeerAndroid;
      const option = 'lock-after-session-end';
      bool lockValue() => bind.sessionGetToggleOptionSync(sessionId: ffi.sessionId, arg: option);
      final status = pi.platformAdditions['deskkite_output_state'];
      final muted = canMute && (status == 2 || status == 3) ? status == 2 : null;
      final hint = readOnly ? '观看模式只读' : !canMute ? '对端不支持或未授权'
          : status == 4 ? '音频设备不可用' : muted != null ? (muted ? '已静音' : '未静音')
          : failed ? '超时，请重新打开' : '正在读取…';
      return DeskKiteSecurityPanel(
        protected: active, readOnly: readOnly, modes: modes, selected: index + 1,
        onMode: entries.any((e) => e.onChanged != null) && !readOnly ? (value) {
          if (readOnly) return;
          if (value == 0) {
            if (index >= 0) entries[index].onChanged?.call(false);
          } else {
            entries[value - 1].onChanged?.call(true);
          }
        } : null,
        muted: muted, muteHint: hint,
        onMute: muted == null ? null : (value) => setState(() => sendMute(value ? 'mute' : 'unmute')),
        locked: canLock && lockValue(),
        onLock: !canLock ? null : (value) async {
          if (readOnly || !model.keyboard || lockValue() == value) return;
          await bind.sessionToggleOption(sessionId: ffi.sessionId, value: option);
          if (mounted) setState(() {});
        },
      );
    }),
  );
}
