using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows.Forms;
using System.Reflection;
using System.Diagnostics;
using System.Security.Cryptography;
using System.Collections.Generic;

class Setup {
    const string Name = "DeskKite";
    const string Receipt = ".deskkite-preview-install";
    const string Journal = ".deskkite-preview-upgrade";
    const string Header = "DeskKite Preview Windows x64 / 1";
    static readonly string[] Payload = {"DeskKitePreview.exe", "dk_engine.dll", "LICENSE.txt"};
    static readonly string[] Managed = Payload.Concat(new[]{Receipt}).ToArray();
    static readonly string[] PublishOrder = {Payload[1], Payload[2], Receipt, Payload[0]};
    static readonly Encoding Utf8 = new UTF8Encoding(false);

    // Fingerprints of the three-file bundles produced before installation receipts existed.
    static readonly HashSet<string> Legacy = new HashSet<string> {
        "0e4623debf81743fee957f1b8d6f2b3759bba300de95736fd2b7a8861c2f8a80",
        "137c493131ee8e3df804050be5adc1cfec02469ef1ba5064f81c83b1acab40d1",
        "1fda363537033e8c17fbe2a90fad39cfa0510ff9437a941bc7947fd387e9a24c",
        "2fd94d0b9c4e2516e08f3971ce971d086d6f4f5f95a392492604ffc829f267ae",
        "375132b8b1c8e588ee0b3926b4cd55f55fecf71546ef99f8a28b7f7d88d650dd",
        "40b7157929df5151b172a389bd83e58cb01d0699778752bd590e1b1ed474226f",
        "58deb391291e18aa7e297789b4ed47736cde320068aea3ae98c7879a5a551ed3",
        "5c1fa1ae92ed6ce6abfbbdfe12f48f7237359cd434d072b1792c0a9186ee6f83",
        "6b9b05b2e04c008feb23d96b18a4468918e6853877a2d2eab93ea418c446f7bb",
        "7b22fb247de3c7b504604c0060c35f40b4d12b71240a8793f6c148acaf47075d",
        "7be83164673e631f6a66755f9d3ce22cc4c903f1384b28bf8cd2c8420fdb9b90",
        "7c756baabac7f38f4f2dcd50bf5f92c2c81440ef86860be7032c25993e97f86d",
        "835a806e1af49d9dfc1d342d2bf4a7cacf07b5f412e1314718cc0faef01eb29f",
        "93a27626b6626ac4e74d0f9b60d338b6c2531525105b803b49ebcef8274bbefc",
        "b0fe8c48dffb8852c0138a483b1754e36071e014944a22c4c399a225a4a616fa",
        "b1f420acf4f8966d0df44c88913a2580da0bf4e848b78241caa329a2d06ae873",
        "b496c8d4cf26a960917c9802352f79a81100927383a0854931e96c2aab248971",
        "b615377ee9bb199fd6df028f74b7b9216d64b172c41633ab99765623b84d4e6c",
        "b87877e0c74417738279be7ec075b2d8e0f632dde90a060f95486568118b1747",
        "bae0f6573f824028f87d86f82e2b2204effdba97dcb176db709bbc9dbadaf90b",
        "bda4f1d8addf2aa065b539f69ceb8a3a14b53a0e85b92ad34a73ba87d7e8cfe3",
        "e6aec974a5e6a8529f1ce166cdc8ab6ab55ff6760cc65bbae54866973a3a0471",
        "f1781f356274e51d7e1c794a16f1ad703dd1380516659e48aa587bb403e31a6e",
        "f2fd0a1757c3966e94ea9f9ea365b8412b0573d778ed6396827ca8eafc5bfc02",
    };

    static string Hash(Stream input) {
        using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(input)).Replace("-", "").ToLowerInvariant();
    }
    static string HashText(string text) {
        using (var input = new MemoryStream(Utf8.GetBytes(text))) return Hash(input);
    }
    static FileAttributes? Attr(string path) {
        try { return File.GetAttributes(path); }
        catch (FileNotFoundException) { return null; }
        catch (DirectoryNotFoundException) { return null; }
    }
    static bool Exists(string path, bool folder) {
        var a = Attr(path);
        if (!a.HasValue) return false;
        if ((a.Value & FileAttributes.ReparsePoint) != 0 || ((a.Value & FileAttributes.Directory) != 0) != folder)
            throw new IOException("路径类型不符合预期，请核对 " + path);
        return true;
    }
    static string FileHash(string path) {
        if (!Exists(path, false)) return "-";
        using (var input = File.OpenRead(path)) return Hash(input);
    }
    static string[] Snapshot(string dir) {
        return Managed.Select(name => FileHash(Path.Combine(dir, name))).ToArray();
    }
    static string ReceiptText(string[] hashes) {
        return Header + "\n" + string.Join("\n", hashes.Take(3)) + "\n";
    }
    static bool Owned(string[] hashes) {
        if (hashes.Take(3).Contains("-")) return false;
        var fingerprint = HashText(ReceiptText(hashes));
        return hashes[3] == fingerprint || (hashes[3] == "-" && Legacy.Contains(fingerprint));
    }
    static void Extract(string stage) {
        foreach (var name in Payload) {
            using (var input = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
            using (var output = new FileStream(Path.Combine(stage, name), FileMode.CreateNew, FileAccess.Write)) {
                input.CopyTo(output); output.Flush(true);
            }
        }
        var hashes = Payload.Select(n => FileHash(Path.Combine(stage, n))).ToArray();
        File.WriteAllText(Path.Combine(stage, Receipt), ReceiptText(hashes), Utf8);
    }
    static void CheckEngine(string dir) {
        var start = new ProcessStartInfo(Path.Combine(dir, Payload[0]), "--check-install-engine") {
            WorkingDirectory = Environment.SystemDirectory, UseShellExecute = false, CreateNoWindow = true
        };
        using (var child = Process.Start(start)) {
            if (!child.WaitForExit(20000)) {
                if (!child.HasExited) {
                    try { child.Kill(); } catch (InvalidOperationException) { if (!child.HasExited) throw; }
                }
                child.WaitForExit();
                throw new IOException("新版程序启动检查超时。");
            }
            if (child.ExitCode != 0) throw new IOException("新版程序无法加载安装包中的远控引擎。");
        }
    }

    static void PublishNewDirectory(string stage, string dest) {
        // Windows can briefly retain a handle after the staged executable exits.
        var elapsed = Stopwatch.StartNew();
        while (true) {
            try { Directory.Move(stage, dest); return; }
            catch (Exception ex) {
                int error = ex.HResult & 0xffff;
                if (!(ex is IOException || ex is UnauthorizedAccessException) ||
                    (error != 5 && error != 32 && error != 33) || elapsed.ElapsedMilliseconds >= 3000 ||
                    File.Exists(dest) || Directory.Exists(dest)) throw;
            }
            System.Threading.Thread.Sleep(100);
        }
    }

    static void StagePayload(string stage, bool upgrading) {
        // Run only our extracted payload, away from extra files in the chosen destination.
        var dir = upgrading ? Directory.CreateDirectory(Path.Combine(stage, "payload")).FullName : stage;
        try {
            Extract(dir);
            CheckEngine(dir);
            if (upgrading) {
                foreach (var name in Managed)
                    File.Move(Path.Combine(dir, name), Path.Combine(stage, "next-" + name));
            }
        } finally { if (upgrading) Clean(dir, false); }
    }

    static string Scratch(string dest) { return dest + "." + Guid.NewGuid().ToString("N"); }

    // Clean only installer-owned regular files. Unknown files and links are left for inspection.
    static void CheckEntries(string dir, bool journal) {
        var allowed = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var name in Managed) {
            if (journal) { allowed.Add("next-"+name); allowed.Add("prev-"+name); }
            else allowed.Add(name);
        }
        if (journal) allowed.Add("manifest");
        foreach (var p in Directory.GetFileSystemEntries(dir))
            if (!allowed.Contains(Path.GetFileName(p)) || !Exists(p, false)) throw new IOException("安装暂存目录内容已改变：" + dir);
    }
    static void Clean(string dir, bool journal) {
        if (!Exists(dir, true)) return;
        CheckEntries(dir, journal);
        foreach (var p in Directory.GetFiles(dir)) File.Delete(p);
        Directory.Delete(dir);
    }
    static void Retire(string dir) {
        var stale = Scratch(dir);
        Directory.Move(dir, stale);
        // The commit or rollback is complete once the journal has been renamed.
        try { Clean(stale, true); } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    static string Previous(string dest, string[] installed) {
        return Path.Combine(dest, ".deskkite-preview-previous-" + HashText(ReceiptText(installed)));
    }

    static void ReadManifest(string dir, out string[] old, out string[] next) {
        CheckEntries(dir, true);
        var manifest=Path.Combine(dir, "manifest");
        if (!Exists(manifest, false) || new FileInfo(manifest).Length > 1024) throw new IOException("升级记录无法识别：" + dir);
        var lines=File.ReadAllLines(manifest,Utf8);
        if (lines.Length!=9 || lines[0]!=Header) throw new IOException("升级记录不完整：" + dir);
        old=lines.Skip(1).Take(4).ToArray();
        next=lines.Skip(5).ToArray();
        if (!Owned(old) || !Owned(next) || next[3]=="-") throw new IOException("升级记录校验失败：" + dir);
    }

    static void CheckPrevious(string dir, string[] installed, string[] expectedOld = null) {
        string[] old, next;
        ReadManifest(dir, out old, out next);
        if (!next.SequenceEqual(installed) || (expectedOld != null && !expectedOld.SequenceEqual(old))) throw new IOException("恢复副本与已安装版本不匹配。");
        for (int i = 0; i < Managed.Length; i++) {
            if (FileHash(Path.Combine(dir, "prev-" + Managed[i])) != old[i] ||
                Exists(Path.Combine(dir, "next-" + Managed[i]), false))
                throw new IOException("恢复副本校验失败：" + Managed[i]);
        }
    }

    static FileStream InstallLock(string dest) {
        return new FileStream(dest+".install-lock", FileMode.CreateNew, FileAccess.Write, FileShare.None, 1, FileOptions.DeleteOnClose);
    }

    static void RestorePrevious(string dest) {
        using (var guard = InstallLock(dest)) {
            if (!Exists(dest, true)) throw new IOException("找不到 DeskKite 安装目录。");
            if (Exists(Path.Combine(dest, Journal), true)) { Recover(dest); return; }
            RestoreBackup(dest, null);
        }
    }

    // Caller holds InstallLock. Automatic recovery must match this upgrade on both sides.
    static void RestoreBackup(string dest, Installation expected) {
        var installed = expected == null ? Snapshot(dest) : CheckInstalled(dest, expected);
        if (!Owned(installed)) throw new IOException("当前安装文件已更改，无法确认恢复目标。");
        var backup = Previous(dest, installed);
        if (!Exists(backup, true)) throw new IOException("找不到此版本的恢复副本。");
        CheckPrevious(backup, installed, expected == null ? null : expected.Before);
        foreach (var name in Managed)
            using (File.Open(Path.Combine(dest,name),FileMode.Open,FileAccess.Read,FileShare.None)) {}
        Directory.Move(backup, Path.Combine(dest, Journal));
        Recover(dest);
    }

    static bool Recover(string dest) {
        var dir = Path.Combine(dest, Journal);
        if (!Exists(dir, true)) return false;
        string[] old, next;
        ReadManifest(dir, out old, out next);
        // Verify the entire rollback before changing any file.
        for (int i=0; i<Managed.Length; i++) {
            string saved=FileHash(Path.Combine(dir,"prev-"+Managed[i])), current=FileHash(Path.Combine(dest,Managed[i]));
            if (saved!="-" && saved!=old[i] || saved=="-" && old[i]!="-" && current!=old[i] ||
                (saved!="-" || old[i]=="-") && current!="-" && current!=next[i])
                throw new IOException("升级期间文件已改变，请保留现场：" + Managed[i]);
        }
        foreach (var name in PublishOrder) {
            int i=Array.IndexOf(Managed,name);
            var saved=Path.Combine(dir,"prev-"+name); var target=Path.Combine(dest,name);
            if (Exists(saved,false)) {
                if (Exists(target,false)) File.Replace(saved,target,null);
                else File.Move(saved,target);
            } else if (old[i]=="-" && Exists(target,false)) File.Delete(target);
        }
        if (!Snapshot(dest).SequenceEqual(old)) throw new IOException("旧版恢复校验失败。");
        Retire(dir);
        return true;
    }

    enum InstallOutcome { Installed, Recovered }

    sealed class Installation {
        public readonly string[] Before, Current;
        public Installation(string[] before, string[] current) { Before = before; Current = current; }
    }

    static InstallOutcome Install(string dest, Action<string> checkpoint=null) {
        Installation ignored;
        return InstallChecked(dest, out ignored, checkpoint);
    }

    static InstallOutcome InstallChecked(string dest, out Installation result, Action<string> checkpoint=null) {
        result = null;
        // The file lock covers all Windows sessions and is released by the OS on process exit.
        using (var guard = InstallLock(dest)) {
            bool existing = Exists(dest,true);
            if (existing && Recover(dest)) return InstallOutcome.Recovered;
            var old=existing ? Snapshot(dest) : null;
            if (existing && !Owned(old)) throw new IOException("无法识别此目录中的 DeskKite 安装，或程序文件已更改。请选择其他位置。");
            var stage=Scratch(existing ? Path.Combine(dest, Journal) : dest);
            Directory.CreateDirectory(stage);
            try {
                var prefix=existing ? "next-" : "";
                StagePayload(stage,existing);
                var next=Managed.Select(n=>FileHash(Path.Combine(stage,prefix+n))).ToArray();
                if (!existing || next.SequenceEqual(old)) {
                    if (!existing) PublishNewDirectory(stage,dest);
                    result = new Installation(null, next);
                    return InstallOutcome.Installed;
                }
                var backup = Previous(dest, next);
                var earlier = Previous(dest, old);
                if (Exists(backup, true)) throw new IOException("恢复副本路径已存在，请核对 " + backup);
                // Check for in-use binaries before temporarily removing the program entry point.
                foreach (var n in Payload) using (File.Open(Path.Combine(dest,n),FileMode.Open,FileAccess.Read,FileShare.None)) {}
                File.WriteAllLines(Path.Combine(stage,"manifest"),new[]{Header}.Concat(old).Concat(next),Utf8);
                var journal=Path.Combine(dest,Journal);
                Directory.Move(stage,journal);
                try {
                    foreach (var n in Managed) {
                        int i=Array.IndexOf(Managed,n);
                        var target=Path.Combine(dest,n);
                        if (FileHash(target)!=old[i]) throw new IOException("升级期间文件已改变：" + n);
                        if (old[i]!="-") File.Move(target,Path.Combine(journal,"prev-"+n));
                        if (checkpoint!=null) checkpoint("backup/"+n);
                    }
                    foreach (var n in PublishOrder) {
                        File.Move(Path.Combine(journal,"next-"+n),Path.Combine(dest,n));
                        if (checkpoint!=null) checkpoint("publish/"+n);
                    }
                    if (!Snapshot(dest).SequenceEqual(next)) throw new IOException("升级文件校验失败。");
                    CheckPrevious(journal, next, old);
                    Directory.Move(journal, backup);
                    result = new Installation(old, next);
                } catch { Recover(dest); throw; }
                // Retire only a complete, recognized prior backup after the new one is committed.
                try { if (Exists(earlier, true)) { CheckPrevious(earlier, old); Retire(earlier); } }
                catch (IOException) {} catch (UnauthorizedAccessException) {}
                return InstallOutcome.Installed;
            } finally { Clean(stage,existing); }
        }
    }

    static string[] CheckInstalled(string dest, Installation installation) {
        if (!Exists(dest, true) || Exists(Path.Combine(dest, Journal), true))
            throw new IOException("安装目录已改变，请重新核对。");
        var current = Snapshot(dest);
        if (!current.SequenceEqual(installation.Current))
            throw new IOException("程序文件已改变，请重新核对。");
        return current;
    }

    enum LaunchOutcome { Ready, Closed, Unconfirmed, Failed, Restored }

    static LaunchOutcome ObserveStartup(Process child, int timeoutMs) {
        var timer = Stopwatch.StartNew();
        long visibleSince = -1;
        while (timer.ElapsedMilliseconds < timeoutMs) {
            if (child.WaitForExit(100))
                return child.ExitCode == 0 ? LaunchOutcome.Closed : LaunchOutcome.Failed;
            child.Refresh();
            var title = child.MainWindowTitle;
            if (title != Name && title != Name + " · 设备身份") visibleSince = -1;
            else if (visibleSince < 0) visibleSince = timer.ElapsedMilliseconds;
            else if (timer.ElapsedMilliseconds - visibleSince >= 1000 && !child.HasExited)
                return LaunchOutcome.Ready;
        }
        // A slow application may still finish starting. Never terminate it or replace its files.
        return LaunchOutcome.Unconfirmed;
    }

    static LaunchOutcome Launch(string dest, Installation installation, int timeoutMs) {
        using (var guard = InstallLock(dest)) {
            CheckInstalled(dest, installation);
            var start = new ProcessStartInfo(Path.Combine(dest, Payload[0])) {
                WorkingDirectory = Environment.SystemDirectory, UseShellExecute = false
            };
            Process child;
            try { child = Process.Start(start); }
            catch (System.ComponentModel.Win32Exception) { child = null; }
            if (child != null) {
                using (child) {
                    var outcome = ObserveStartup(child, timeoutMs);
                    if (outcome != LaunchOutcome.Failed) return outcome;
                }
            }
            if (installation.Before == null) return LaunchOutcome.Failed;
            RestoreBackup(dest, installation);
            return LaunchOutcome.Restored;
        }
    }

    static int OfferLaunch(string dest, Installation installation) {
        var notice = installation.Before == null ? "" :
            "\n如果无法启动或主窗口尚未稳定显示时程序异常退出，将尝试自动恢复上一版。";
        if (MessageBox.Show("已安装到 "+dest+"。现在启动吗？"+notice,Name,
                MessageBoxButtons.YesNo,MessageBoxIcon.Question)!=DialogResult.Yes) return 0;
        try {
            switch (Launch(dest, installation, 20000)) {
                case LaunchOutcome.Ready:
                case LaunchOutcome.Closed: return 0;
                case LaunchOutcome.Unconfirmed:
                    MessageBox.Show("尚未确认主窗口已打开，程序可能仍在启动。未更改安装文件。", Name);
                    return 0;
                case LaunchOutcome.Restored:
                    MessageBox.Show("新版启动失败，已恢复上一版。请手动启动 Preview。", Name);
                    break;
                default:
                    MessageBox.Show("Preview 启动失败。请检查安装目录后重试。", Name);
                    break;
            }
        } catch (Exception ex) {
            MessageBox.Show("无法确认启动或恢复结果。请保留安装目录，退出 DeskKite 后重新运行安装器。\n"+ex.Message,Name);
        }
        return 1;
    }

    static void SelfTest() {
        var root=Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try {
            var dest=Path.Combine(root,Name);
            Install(dest);
            var expected=Snapshot(dest);
            foreach (var n in Payload) using (var s=Assembly.GetExecutingAssembly().GetManifestResourceStream(n))
                if (Hash(s)!=expected[Array.IndexOf(Payload,n)]) throw new Exception("resource");
            var userFile=Path.Combine(dest,"用户文件.txt");
            File.WriteAllText(userFile,"保留");
            Install(dest);
            File.AppendAllText(Path.Combine(dest,Payload[2]),"previous");
            var digest=Snapshot(dest);
            File.WriteAllText(Path.Combine(dest,Receipt),ReceiptText(digest),Utf8);
            var old=Snapshot(dest);
            foreach (var point in new[]{"backup/"+Payload[0],"publish/"+Payload[1],"publish/"+Payload[0]}) {
                bool hit=false;
                try {
                    Install(dest,p=>{ if(p==point){hit=true;throw new OperationCanceledException();} });
                } catch(OperationCanceledException) {}
                if (!hit || !Snapshot(dest).SequenceEqual(old) || Directory.Exists(Path.Combine(dest,Journal))) throw new Exception("rollback "+point);
            }
            Install(dest);
            if (!Snapshot(dest).SequenceEqual(expected) || File.ReadAllText(userFile)!="保留") throw new Exception("upgrade");
            Install(dest); // Reinstalling the same version must keep its fallback.
            var backup = Previous(dest, expected);
            var foreign = Path.Combine(backup,"other.txt");
            File.WriteAllText(foreign,"keep");
            try { RestorePrevious(dest); throw new Exception("foreign backup accepted"); }
            catch (IOException) {}
            if (!Snapshot(dest).SequenceEqual(expected) || !File.Exists(foreign)) throw new Exception("guard");
            File.Delete(foreign);
            // State left by a stopped restore after its first file replacement.
            var journal = Path.Combine(dest, Journal);
            Directory.Move(backup, journal);
            var first = PublishOrder[0];
            File.Replace(Path.Combine(journal, "prev-" + first), Path.Combine(dest, first), null);
            if (Install(dest) != InstallOutcome.Recovered || !Snapshot(dest).SequenceEqual(old) ||
                Directory.Exists(journal)) throw new Exception("recovery reinstalled the update");
            Install(dest);
            RestorePrevious(dest);
            if (!Snapshot(dest).SequenceEqual(old) || Directory.Exists(backup) || File.ReadAllText(userFile)!="保留")
                throw new Exception("previous version");
        } finally { Directory.Delete(root,true); }
    }

    static void WritePortableReceipt() {
        var dir = Directory.GetCurrentDirectory();
        var hashes = Snapshot(dir);
        foreach (var name in Payload) {
            using (var resource = Assembly.GetExecutingAssembly().GetManifestResourceStream(name)) {
                if (Hash(resource) != hashes[Array.IndexOf(Payload, name)])
                    throw new InvalidDataException("Portable staging file mismatch: " + name);
            }
        }
        var bytes = Utf8.GetBytes(ReceiptText(hashes));
        using (var stream = new FileStream(Path.Combine(dir, Receipt), FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
            stream.Write(bytes, 0, bytes.Length);
            stream.Flush(true);
        }
    }

    [STAThread] static int Main(string[] args) {
        if (args.Length==1 && args[0]=="--portable-receipt") {
            try { WritePortableReceipt(); return 0; } catch(Exception ex) { Console.Error.WriteLine(ex); return 2; }
        }
        if (args.Length==1 && args[0]=="--self-test") {
            try { SelfTest(); return 0; } catch(Exception ex) { Console.Error.WriteLine(ex); return 2; }
        }
        Application.EnableVisualStyles();
        using (var d=new FolderBrowserDialog()) {
            d.Description="选择安装父目录，或选中现有的 DeskKite 文件夹进行升级。升级前请退出 DeskKite。";
            d.SelectedPath=Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            if (d.ShowDialog()!=DialogResult.OK) return 0;
            var selected=new DirectoryInfo(d.SelectedPath);
            var dest=selected.Name.Equals(Name,StringComparison.OrdinalIgnoreCase) ? selected.FullName : Path.Combine(selected.FullName,Name);
            try {
                if (Exists(dest, true) && Exists(Path.Combine(dest, Journal), true)) {
                    if (MessageBox.Show("上次操作中断。现在恢复上一个完整版本？\n" + dest, Name,
                            MessageBoxButtons.OKCancel, MessageBoxIcon.Question) != DialogResult.OK) return 0;
                    bool recovered;
                    using (var guard = InstallLock(dest)) recovered = Recover(dest);
                    MessageBox.Show(recovered ? "已恢复上一个完整版本。" : "恢复操作已由其他进程处理。", Name);
                    return 0;
                }
                if (Exists(dest, true)) {
                    var current = Snapshot(dest);
                    if (Owned(current) && Exists(Previous(dest,current),true)) {
                        var choice = MessageBox.Show("恢复上次升级前的版本？\n是：恢复上一版\n否：继续安装此安装包\n取消：退出安装程序\n\n"+dest,
                            Name,MessageBoxButtons.YesNoCancel,MessageBoxIcon.Question,MessageBoxDefaultButton.Button3);
                        if (choice==DialogResult.Cancel) return 0;
                        if (choice==DialogResult.Yes) {
                            RestorePrevious(dest);
                            MessageBox.Show("已恢复上一版 DeskKite。",Name);
                            return 0;
                        }
                    }
                }
                if (Directory.Exists(dest) && MessageBox.Show("在以下目录更新 DeskKite？\n"+dest,Name,MessageBoxButtons.OKCancel)!=DialogResult.OK) return 0;
                Installation installation;
                if (InstallChecked(dest, out installation) == InstallOutcome.Recovered) {
                    MessageBox.Show("已恢复上一个完整版本。",Name);
                    return 0;
                }
                return OfferLaunch(dest, installation);
            } catch(Exception ex) { MessageBox.Show("安装未完成。请退出 DeskKite 后重试。\n"+ex.Message,Name);return 1; }
        }
    }
}
