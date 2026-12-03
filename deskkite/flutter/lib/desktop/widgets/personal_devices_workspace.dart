import 'dart:convert';
import 'package:flutter/material.dart';
import '../../common.dart';
import '../../models/platform_model.dart';
import '../../models/peer_model.dart';
import '../pages/connection_page.dart';
import '../pages/desktop_setting_page.dart' show DeskKiteRemotePreferences;
import 'desklink_shell.dart';
import 'deskkite_design.dart';

class PersonalDevice {
  const PersonalDevice({required this.id, required this.name});
  final String id, name;
  Map<String, String> toJson() => {'id': id, 'name': name};
  static List<PersonalDevice> decode(String value) {
    if (value.isEmpty) return [];
    final list = jsonDecode(value) as List;
    return list
        .map((e) =>
            PersonalDevice(id: e['id'] as String, name: e['name'] as String))
        .toList();
  }
}

enum _PersonalSection { devices, device, assistance, history, settings }

class PersonalDevicesWorkspace extends StatefulWidget {
  const PersonalDevicesWorkspace(
      {super.key,
      required this.identity,
      this.onSettings,
      this.remoteActionsRestricted = false});
  final Widget identity;
  final VoidCallback? onSettings;
  final bool remoteActionsRestricted;
  @override
  State<PersonalDevicesWorkspace> createState() =>
      _PersonalDevicesWorkspaceState();
}

class _PersonalDevicesWorkspaceState extends State<PersonalDevicesWorkspace> {
  static const _storageKey = 'personal-devices-v1';
  List<PersonalDevice> _devices = [];
  PersonalDevice? _selected;
  var _section = _PersonalSection.devices;
  bool _loadFailed = false;
  String _query = '';

  void _openDevice(PersonalDevice device) => setState(() {
        _selected = device;
        _section = _PersonalSection.device;
      });

  @override
  void initState() {
    super.initState();
    try {
      _devices =
          PersonalDevice.decode(bind.mainGetLocalOption(key: _storageKey));
    } catch (e) {
      _loadFailed = true;
      debugPrint('Cannot read personal device list: $e');
    }
  }

  Future<bool> _save(List<PersonalDevice> devices) async {
    try {
      final value = jsonEncode(devices.map((e) => e.toJson()).toList());
      await bind.mainSetLocalOption(key: _storageKey, value: value);
      if (bind.mainGetLocalOption(key: _storageKey) != value)
        throw StateError('save not confirmed');
      if (!mounted) return false;
      setState(() => _devices = devices);
      return true;
    } catch (e) {
      if (mounted) showToast('设备列表保存失败，请重试');
      return false;
    }
  }

  Future<void> _addDevice([PersonalDevice? existing]) async {
    var name = existing?.name ?? '';
    var id = existing?.id ?? '';
    String? error;
    final result = await showDialog<PersonalDevice>(
        context: context,
        builder: (context) => StatefulBuilder(
            builder: (context, update) => AlertDialog(
                  title: Text(existing == null ? '添加我的设备' : '编辑设备'),
                  content: SizedBox(
                      width: 360,
                      child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            const Text('输入你自己电脑上的设备 ID。添加后仍需按原有方式验证连接权限。',
                                style: TextStyle(fontSize: 13, height: 1.5)),
                            const SizedBox(height: 18),
                            TextFormField(
                                initialValue: name,
                                onChanged: (value) => name = value,
                                autofocus: true,
                                decoration: const InputDecoration(
                                    labelText: '设备名称',
                                    hintText: '例如：家里的 Mac mini')),
                            const SizedBox(height: 14),
                            TextFormField(
                                initialValue: id,
                                onChanged: (value) => id = value,
                                decoration: InputDecoration(
                                    labelText: '设备 ID', errorText: error)),
                          ])),
                  actions: [
                    TextButton(
                        onPressed: () => Navigator.pop(context),
                        child: const Text('取消')),
                    FilledButton(
                        onPressed: () {
                          final value = id.replaceAll(RegExp(r'\s+'), '');
                          if (value.isEmpty || name.trim().isEmpty) {
                            update(() => error = '请填写设备名称和 ID');
                            return;
                          }
                          if (_devices.any(
                              (e) => e.id == value && e.id != existing?.id)) {
                            update(() => error = '这台设备已经添加');
                            return;
                          }
                          if (value ==
                              gFFI.serverModel.serverId.text
                                  .replaceAll(' ', '')) {
                            update(() => error = '本机已在设备列表中');
                            return;
                          }
                          Navigator.pop(context,
                              PersonalDevice(id: value, name: name.trim()));
                        },
                        child: Text(existing == null ? '添加设备' : '保存修改'))
                  ],
                )));
    if (!mounted || (existing != null && widget.remoteActionsRestricted)) return;
    if (result != null) {
      final saved = await _save(existing == null
          ? [..._devices, result]
          : _devices.map((e) => e.id == existing.id ? result : e).toList());
      if (saved && mounted && _selected?.id == existing?.id)
        setState(() => _selected = result);
    }
  }

  Widget _deviceTile(PersonalDevice device) => Padding(
      padding: const EdgeInsets.symmetric(horizontal: 10),
      child: ListTile(
          dense: true,
          selected:
              _selected?.id == device.id && _section == _PersonalSection.device,
          selectedTileColor: Theme.of(context).hoverColor,
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
          leading: const Icon(Icons.computer_outlined,
              color: Color(0xFF347FFF), size: 23),
          title: Text(device.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(fontSize: 13)),
          onTap: () => setState(() {
                _selected = device;
                _section = _PersonalSection.device;
              })));

  Widget _overview() {
    final visible = _devices
        .where((e) =>
            '${e.name} ${e.id}'.toLowerCase().contains(_query.toLowerCase()))
        .toList();
    return Column(children: [
      KitePageHeader('我的设备',
          trailing: FilledButton.icon(
              onPressed: _loadFailed ? null : () => _addDevice(),
              icon: const Icon(Icons.add, size: 17),
              label: const Text('添加设备'))),
      Expanded(
          child: ListView(padding: const EdgeInsets.all(28), children: [
        KitePanel(
            padding: const EdgeInsets.all(16),
            child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              const Icon(Icons.info_outline, color: kiteBlue, size: 21),
              const SizedBox(width: 12),
              Expanded(
                  child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                    const Text('让自己的电脑随时在身边',
                        style: TextStyle(
                            fontSize: 14, fontWeight: FontWeight.w500)),
                    const SizedBox(height: 6),
                    Text('添加另一台电脑的设备 ID，即可从这里访问桌面、文件和终端。设备列表保存在本机。',
                        style: TextStyle(
                            fontSize: 13,
                            height: 1.6,
                            color: Theme.of(context).hintColor)),
                  ])),
            ])),
        const SizedBox(height: 24),
        Row(children: [
          Expanded(
              child: Text('电脑  ${_devices.length}',
                  style: const TextStyle(
                      fontSize: 14, fontWeight: FontWeight.w500))),
          if (_devices.isNotEmpty)
            SizedBox(
                width: 190,
                child: TextField(
                    onChanged: (value) => setState(() => _query = value),
                    decoration: const InputDecoration(
                        hintText: '搜索名称或 ID',
                        prefixIcon: Icon(Icons.search, size: 18)))),
        ]),
        const SizedBox(height: 14),
        if (_loadFailed)
          const KitePanel(child: Text('设备列表读取失败，原有记录已保留。请重新打开应用后重试。')),
        for (final device in visible)
          Padding(
              padding: const EdgeInsets.only(bottom: 10),
              child: KitePanel(
                  padding: EdgeInsets.zero,
                  child: ListTile(
                      contentPadding: const EdgeInsets.symmetric(
                          horizontal: 18, vertical: 8),
                      leading: const Icon(Icons.computer_outlined,
                          color: kiteBlue, size: 28),
                      title: Text(device.name,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(fontSize: 15)),
                      subtitle: Text('ID  ${device.id}',
                          style: const TextStyle(fontSize: 12)),
                      trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                        if (!widget.remoteActionsRestricted)
                          PopupMenuButton<String>(
                            tooltip: '设备操作',
                            onSelected: (value) async {
                              if (!mounted || widget.remoteActionsRestricted) {
                                return;
                              }
                              if (value == 'edit') {
                                await _addDevice(device);
                              } else {
                                await _save(_devices
                                    .where((e) => e.id != device.id)
                                    .toList());
                              }
                            },
                            itemBuilder: (_) => const [
                                  PopupMenuItem(
                                      value: 'edit', child: Text('编辑设备')),
                                  PopupMenuItem(
                                      value: 'remove', child: Text('从我的设备移除'))
                                ]),
                        const Icon(Icons.chevron_right, size: 20),
                      ]),
                      onTap: () => _openDevice(device)))),
        if (_devices.isEmpty && !_loadFailed)
          Padding(
              padding: const EdgeInsets.symmetric(vertical: 32),
              child: Column(children: [
                Image.asset('assets/desklink-icon.png', width: 60, height: 60),
                const SizedBox(height: 16),
                const Text('添加你的第一台远程电脑',
                    style:
                        TextStyle(fontSize: 15, fontWeight: FontWeight.w500)),
                const SizedBox(height: 8),
                Text('自己的设备，集中管理，一键访问。',
                    style: TextStyle(
                        fontSize: 12, color: Theme.of(context).hintColor)),
                const SizedBox(height: 18),
                OutlinedButton.icon(
                    onPressed: () => _addDevice(),
                    icon: const Icon(Icons.add, size: 17),
                    label: const Text('添加我的电脑')),
              ])),
        if (_devices.isNotEmpty && visible.isEmpty)
          const Padding(
              padding: EdgeInsets.all(28),
              child: Center(child: Text('没有匹配的设备'))),
      ])),
      OnlineStatusWidget(showActions: !widget.remoteActionsRestricted),
    ]);
  }

  @override
  Widget build(BuildContext context) {
    Widget content;
    if (_section == _PersonalSection.devices) {
      content = _overview();
    } else if (_section == _PersonalSection.settings) {
      content = widget.onSettings == null ? _overview() : const DeskKiteRemotePreferences();
    } else if (widget.remoteActionsRestricted) {
      final device = _section == _PersonalSection.device ? _selected : null;
      final title = device?.name ??
          (_section == _PersonalSection.history ? '连接记录' : '临时协助');
      final instruction = switch (_section) {
        _PersonalSection.history => '请在这台 Windows 电脑上查看连接记录。',
        _PersonalSection.assistance => '请在这台 Windows 电脑上使用临时协助。',
        _ => '请在这台 Windows 电脑上发起新的连接。',
      };
      content = Column(children: [
        KitePageHeader(title,
            subtitle: device == null ? null : '我的设备 · ID ${device.id}'),
        Expanded(child: Center(child: Text(instruction))),
        const OnlineStatusWidget(showActions: false),
      ]);
    } else {
      final selected = _section == _PersonalSection.device ? _selected : null;
      content = ConnectionPage(
          recentOnly: _section == _PersonalSection.history,
          browseTitle: '连接记录',
          localIdentity:
              _section == _PersonalSection.assistance ? widget.identity : null,
          personalDevice: selected != null,
          targetPeer: selected == null
              ? null
              : Peer.fromJson({'id': selected.id, 'alias': selected.name}));
    }
    return DeskLinkShell(
      identity: const SizedBox.shrink(),
      content: content,
      recent: _section == _PersonalSection.devices,
      remoteSelected: _section == _PersonalSection.assistance,
      favorites: _section == _PersonalSection.history,
      remoteLabel: '临时协助',
      recentLabel: '设备总览',
      settingsLabel: translate('Settings'),
      settingsSelected: _section == _PersonalSection.settings,
      favoritesLabel: '连接记录',
      onRemote: () => setState(() => _section = _PersonalSection.assistance),
      onRecent: () => setState(() => _section = _PersonalSection.devices),
      onFavorites: () {
        if (!widget.remoteActionsRestricted) gFFI.peerTabModel.setCurrentTab(0);
        setState(() => _section = _PersonalSection.history);
      },
      onSettings: widget.onSettings == null || !widget.remoteActionsRestricted
          ? widget.onSettings
          : () => setState(() => _section = _PersonalSection.settings),
      devices: Material(
        type: MaterialType.transparency,
        child: Column(children: _devices.map(_deviceTile).toList()),
      ),
    );
  }
}
