import AppKit
import CryptoKit
import Darwin

struct InstallError: LocalizedError {
    let reason: String
    init(_ reason: String) { self.reason = reason }
    var errorDescription: String? { reason }
}

private let files = FileManager.default

private func kind(_ url: URL) throws -> mode_t? {
    var info = stat()
    if lstat(url.path, &info) == 0 { return info.st_mode & S_IFMT }
    if errno == ENOENT { return nil }
    throw InstallError("无法检查 \(url.path)。")
}

private func require(_ condition: Bool, _ message: String) throws {
    if !condition { throw InstallError(message) }
}

private func start(_ path: URL, _ arguments: [String] = []) throws -> Process {
    let process = Process()
    process.executableURL = path
    process.arguments = arguments
    process.currentDirectoryURL = URL(fileURLWithPath: "/")
    process.standardInput = FileHandle.nullDevice
    try process.run()
    return process
}

private func preflight(_ path: URL, _ arguments: [String], _ message: String) throws {
    let process = try start(path, arguments)
    let deadline = ProcessInfo.processInfo.systemUptime + 20
    while process.isRunning {
        if ProcessInfo.processInfo.systemUptime >= deadline {
            process.terminate()
            throw InstallError(message + "检查超时。")
        }
        Thread.sleep(forTimeInterval: 0.05)
    }
    try require(process.terminationStatus == 0, message)
}

struct PreviewBundle: Equatable {
    static let name = "DeskKite.app"
    static let executable = "Contents/MacOS/DeskKitePreview"
    static let identifier = "dev.deskkite.preview"
    let digest: String
    let version: String

    // Reject foreign files, links and extra executable content, including inside backups.
    static func inspect(_ app: URL) throws -> PreviewBundle {
        let layout = [
            "": ["Contents"],
            "Contents": ["Info.plist", "MacOS", "Resources", "_CodeSignature"],
            "Contents/MacOS": ["DeskKitePreview", "libdk_engine.dylib"],
            "Contents/Resources": ["AppIcon.icns"],
            "Contents/_CodeSignature": ["CodeResources"]
        ]
        var paths: [String] = []
        for key in layout.keys.sorted() {
            let folder = key.isEmpty ? app : app.appendingPathComponent(key)
            try require(try kind(folder) == S_IFDIR, "应用目录缺失或包含链接。")
            let names = try files.contentsOfDirectory(atPath: folder.path)
            try require(Set(names) == Set(layout[key]!), "应用内容已改变，已保留原文件。")
            for file in names {
                let path = key.isEmpty ? file : key + "/" + file
                if layout[path] == nil { paths.append(path) }
            }
        }
        var hash = SHA256()
        for path in paths.sorted() {
            let url = app.appendingPathComponent(path)
            try require(try kind(url) == S_IFREG, "应用文件缺失或含有链接。")
            let input = try FileHandle(forReadingFrom: url)
            defer { try? input.close() }
            var part = SHA256()
            while let chunk = try input.read(upToCount: 1024 * 1024), !chunk.isEmpty {
                part.update(data: chunk)
            }
            hash.update(data: Data(part.finalize()))
        }
        let plist = try Data(contentsOf: app.appendingPathComponent("Contents/Info.plist"))
        guard let info = try PropertyListSerialization.propertyList(from: plist, format: nil) as? [String: Any],
              info["CFBundleIdentifier"] as? String == identifier,
              info["CFBundleExecutable"] as? String == "DeskKitePreview",
              info["CFBundlePackageType"] as? String == "APPL",
              let version = (info["DeskKitePreviewVersion"] ?? info["CFBundleShortVersionString"]) as? String,
              version.hasPrefix("2."),
              files.isExecutableFile(atPath: app.appendingPathComponent(executable).path)
        else { throw InstallError("无法识别此版本的 DeskKite。") }
        try preflight(URL(fileURLWithPath: "/usr/bin/codesign"),
                      ["--verify", "--deep", "--strict", "-R=identifier \"\(identifier)\"", app.path],
                      "DeskKite 应用签名检查未通过。")
        return PreviewBundle(digest: hash.finalize().map { String(format: "%02x", $0) }.joined(), version: version)
    }
}

struct MacInstall {
    enum Launch: Equatable { case started, closed, failed, restored, uncertain }
    struct Change {
        let current: PreviewBundle
        let previous: PreviewBundle?
    }
    let folder: URL
    var app: URL { folder.appendingPathComponent(PreviewBundle.name) }
    private var storage: URL { folder.appendingPathComponent(".deskkite-preview-recovery") }
    private func slot(_ current: PreviewBundle) -> URL {
        storage.appendingPathComponent(current.digest)
    }
    private func saved(_ current: PreviewBundle, _ previous: PreviewBundle) -> URL {
        slot(current).appendingPathComponent(previous.digest + ".app")
    }

    // No persistent lock file to clean up after a crash.
    private func locked<T>(_ body: () throws -> T) throws -> T {
        let fd = open(folder.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
        guard fd >= 0 else { throw InstallError("无法打开所选文件夹。") }
        defer { close(fd) }
        try require(flock(fd, LOCK_EX | LOCK_NB) == 0, "另一个安装操作尚未完成。")
        return try body()
    }

    private func checkStopped() throws {
        guard try kind(app) != nil else { return }
        var target = stat()
        try require(lstat(app.path, &target) == 0, "无法检查已安装的应用。")
        let running = NSRunningApplication.runningApplications(withBundleIdentifier: PreviewBundle.identifier)
        for process in running where !process.isTerminated {
            guard let url = process.bundleURL else { throw InstallError("请先退出 DeskKite。") }
            var active = stat()
            try require(stat(url.path, &active) == 0 &&
                        (active.st_dev != target.st_dev || active.st_ino != target.st_ino),
                        "请先退出要替换的 DeskKite。")
        }
    }

    func installed() throws -> PreviewBundle? {
        if try kind(app) == nil { return nil }
        return try PreviewBundle.inspect(app)
    }

    func previous(_ current: PreviewBundle) throws -> PreviewBundle? {
        guard let root = try kind(storage) else { return nil }
        try require(root == S_IFDIR, "恢复目录必须是普通文件夹。")
        guard let type = try kind(slot(current)) else { return nil }
        try require(type == S_IFDIR, "恢复记录类型异常。")
        let names = try files.contentsOfDirectory(atPath: slot(current).path)
        guard names.count == 1, let name = names.first, name.hasSuffix(".app") else {
            throw InstallError("恢复目录有额外文件或记录不完整，已保留现场。")
        }
        let backup = try PreviewBundle.inspect(slot(current).appendingPathComponent(name))
        try require(name == backup.digest + ".app" && backup != current, "上一版恢复副本内容已改变。")
        return backup
    }

    private func exchange(_ backup: URL) throws {
        try checkStopped()
        // An interrupted installer never leaves a gap between removing and publishing an app.
        try require(renamex_np(app.path, backup.path, UInt32(RENAME_SWAP)) == 0,
                    "无法交换两个版本。请确认安装位置可写且支持原子交换。")
    }

    private func discard(_ url: URL, ifMatching expected: PreviewBundle) {
        // Only retire a verified, installer-owned bundle. Never remove a directory tree of unknown files.
        guard (try? PreviewBundle.inspect(url)) == expected else { return }
        try? files.removeItem(at: url)
        _ = rmdir(url.deletingLastPathComponent().path)
    }

    func install(source: URL, pinned: String, replacing expected: PreviewBundle?) throws -> Change {
        try locked {
            try checkStopped()
            try require(try installed() == expected, "所选位置的应用已改变，请重新确认。")
            let candidate = try PreviewBundle.inspect(source)
            try require(candidate.digest == pinned, "安装器和应用不属于同一个安装包。")
            if candidate == expected { return Change(current: candidate, previous: nil) }
            let older = try expected.flatMap { try previous($0) }
            if try kind(storage) == nil {
                try require(mkdir(storage.path, 0o700) == 0, "无法创建恢复目录。请选择可写位置。")
            }
            try require(try kind(storage) == S_IFDIR, "恢复目录类型不符。")
            let scratch = storage.appendingPathComponent(UUID().uuidString)
            try require(mkdir(scratch.path, 0o700) == 0, "无法创建安装暂存目录。")
            let stage = scratch.appendingPathComponent(PreviewBundle.name)
            defer {
                if files.fileExists(atPath: stage.path) { discard(stage, ifMatching: candidate) }
                _ = rmdir(scratch.path)
            }
            try files.copyItem(at: source, to: stage)
            try require(try PreviewBundle.inspect(stage) == candidate, "暂存应用与安装包不一致。")
            try preflight(stage.appendingPathComponent(PreviewBundle.executable), ["--check-install-engine"],
                          "新版无法加载远控引擎。")
            try require(try installed() == expected, "安装期间应用已改变。")
            try require(try PreviewBundle.inspect(stage) == candidate, "新版内容已改变。")
            if let old = expected {
                let directory = slot(candidate)
                let backup = saved(candidate, old)
                if try kind(directory) == nil {
                    try require(mkdir(directory.path, 0o700) == 0, "无法创建升级记录。")
                }
                try require(try kind(directory) == S_IFDIR, "升级记录类型异常。")
                let entries = try files.contentsOfDirectory(atPath: directory.path)
                if entries.isEmpty {
                    try require(renamex_np(stage.path, backup.path, UInt32(RENAME_EXCL)) == 0, "无法暂存新版。")
                } else {
                    // A previous attempt stopped just before the swap. Reuse only its exact pair.
                    try require(entries == [backup.lastPathComponent], "已有其他升级记录，请保留现场。")
                    try require(try PreviewBundle.inspect(backup) == candidate, "上次升级暂存文件不符。")
                }
                try exchange(backup)
                if let older = older { discard(saved(old, older), ifMatching: older) }
            } else {
                try require(renamex_np(stage.path, app.path, UInt32(RENAME_EXCL)) == 0,
                            "无法安装到所选位置，请检查写入权限或选择其他文件夹。")
            }
            return Change(current: candidate, previous: expected)
        }
    }

    private func restoreLocked(current: PreviewBundle, old: PreviewBundle) throws {
        try require(try installed() == current, "当前版本已改变，不能恢复。")
        try require(try previous(current) == old, "恢复副本与此次升级不符。")
        let backup = saved(current, old)
        try exchange(backup)
        discard(backup, ifMatching: current)
    }

    func restore(current: PreviewBundle, old: PreviewBundle) throws {
        try locked { try restoreLocked(current: current, old: old) }
    }

    private func observe(_ process: Process, timeout: TimeInterval) -> Launch {
        let deadline = ProcessInfo.processInfo.systemUptime + timeout
        var readySince: TimeInterval?
        while ProcessInfo.processInfo.systemUptime < deadline {
            if !process.isRunning { return process.terminationStatus == 0 ? .closed : .failed }
            let now = ProcessInfo.processInfo.systemUptime
            if NSRunningApplication(processIdentifier: process.processIdentifier)?.isFinishedLaunching == true {
                if let since = readySince, now - since >= 1 { return .started }
                if readySince == nil { readySince = now }
            } else { readySince = nil }
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.1))
        }
        return .uncertain
    }

    func launch(_ change: Change, timeout: TimeInterval = 20) throws -> Launch {
        try locked {
            try checkStopped()
            try require(try installed() == change.current, "安装后应用已改变，已停止启动。")
            let result: Launch
            do {
                let child = try start(app.appendingPathComponent(PreviewBundle.executable))
                result = observe(child, timeout: timeout)
            } catch { result = .failed }
            guard result == .failed, let old = change.previous else { return result }
            try restoreLocked(current: change.current, old: old)
            return .restored
        }
    }
}
