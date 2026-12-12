import AppKit

@main
struct MacSetup {
    private static let title = "DeskKite"
    private static var sibling: URL {
        Bundle.main.bundleURL.deletingLastPathComponent().appendingPathComponent(PreviewBundle.name)
    }

    @discardableResult
    private static func prompt(_ heading: String, _ text: String, _ buttons: [String] = ["好"]) -> Int {
        let alert = NSAlert()
        alert.messageText = heading
        alert.informativeText = text
        for button in buttons { alert.addButton(withTitle: button) }
        if buttons.last == "取消" { alert.buttons.last?.keyEquivalent = "\u{1b}" }
        return alert.runModal().rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
    }

    private static func select(folder: Bool) -> URL? {
        let dialog = NSOpenPanel()
        dialog.message = folder ? "请选择要安装到的文件夹。升级或恢复时，选择原应用所在的文件夹并先退出 DeskKite。"
                                : "请选择同一磁盘映像中的 DeskKite.app。"
        dialog.canChooseDirectories = folder
        dialog.canChooseFiles = !folder
        dialog.canCreateDirectories = folder
        dialog.allowsMultipleSelection = false
        dialog.directoryURL = URL(fileURLWithPath: folder ? "/Applications" : "/Volumes")
        dialog.prompt = "选择"
        guard dialog.runModal() == .OK else { return nil }
        return dialog.url?.resolvingSymlinksInPath()
    }

    private static func run() throws {
        guard let folder = select(folder: true) else { return }
        let setup = MacInstall(folder: folder)
        let old = try setup.installed()
        if let current = old, let previous = try setup.previous(current) {
            let choice = prompt("已保留上次升级前的版本",
                                "\(setup.app.path)\n当前版本 \(current.version)\n上一版 \(previous.version)\n恢复会替换当前应用，保留个人配置。",
                                ["继续安装", "恢复上一版", "取消"])
            if choice == 1 {
                guard prompt("确认恢复上一版？", "当前应用将被替换。请先退出 DeskKite。", ["恢复", "取消"]) == 0 else { return }
                try setup.restore(current: current, old: previous)
                prompt("已恢复上一版", setup.app.path)
                return
            }
            if choice != 0 { return }
        }
        // A translocated installer can be separated from its sibling on the mounted image.
        let source = FileManager.default.fileExists(atPath: sibling.path) ? sibling : select(folder: false)
        guard let source = source else { return }
        let candidate = try PreviewBundle.inspect(source)
        guard candidate.digest == pinnedDigest else { throw InstallError("所选应用与安装器不匹配。") }
        let upgrading = old != nil && candidate != old
        let question = upgrading ? "确认替换现有 DeskKite？" : old == nil ? "安装 \(title)？" : "此位置已有相同的应用"
        let detail = upgrading ? "\n将保留上一版供恢复。若签名身份变化，可能需要重新授权录屏和键鼠。" : ""
        guard prompt(question, "\(setup.app.path)\n版本 \(candidate.version)\(detail)",
                     [upgrading ? "替换" : old == nil ? "安装" : "继续", "取消"]) == 0 else { return }
        let change = try setup.install(source: source, pinned: pinnedDigest, replacing: old)
        let notice = change.previous == nil ? "" : "\n如果无法启动或在启动阶段异常退出，将尝试恢复上一版。"
        guard prompt("应用已就绪", setup.app.path + notice, ["现在启动", "稍后"]) == 0 else { return }
        switch try setup.launch(change) {
        case .restored: prompt("新版启动失败，已恢复上一版", "请手动启动 DeskKite。恢复程序不会修改账号或个人配置。")
        case .failed: prompt("启动失败", "请检查应用权限和本机配置。")
        case .uncertain: prompt("尚未确认启动完成", "程序可能仍在启动。已保留当前版本，未结束进程。")
        case .started, .closed: break
        }
    }

    static func main() {
        if CommandLine.arguments.dropFirst() == ["--check-payload"] {
            guard let bundle = try? PreviewBundle.inspect(sibling), bundle.digest == pinnedDigest else { exit(1) }
            print(bundle.version, bundle.digest)
            return
        }
        let app = NSApplication.shared
        app.setActivationPolicy(.regular)
        app.activate(ignoringOtherApps: true)
        do { try run() }
        catch { prompt("操作未完成", error.localizedDescription + "\n请保留原目录，检查应用和恢复副本后重试。") }
    }
}
