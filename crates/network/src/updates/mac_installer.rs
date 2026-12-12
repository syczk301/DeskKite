#[path = "mac_payload.rs"]
mod payload;
use semver::Version;
use std::{env, fs, path::Path, process::{Command, Stdio}};

const APP: &str = "DeskKite.app";
const UNKNOWN: &str = "安装包已校验。升级后请在设置中检查录屏和键鼠权限。";
const CHANGED: &str = "新版签名身份已变。替换应用后，Mac 可能要求重新授权录屏和键鼠。";
const SAME: &str = "安装包已校验，签名身份与当前 DeskKite 一致。";

fn verify(app: &Path, requirement: &str) -> Result<bool, String> {
    Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "--deep"]).arg(format!("-R={requirement}")).arg(app)
        .stdin(Stdio::null()).output().map(|o| o.status.success())
        .map_err(|_| "无法运行系统签名检查".into())
}

fn declared_version(candidate: &Path, expected: &Version) -> Result<bool, String> {
    let output = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "--"]).arg(candidate.join("Contents/Info.plist"))
        .stdin(Stdio::null()).output().map_err(|_| "无法读取安装包的版本信息")?;
    if !output.status.success() { return Err("无法读取安装包的版本信息".into()); }
    let info: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "无法解析安装包的版本信息")?;
    let short = format!("{}.{}.{}", expected.major, expected.minor, expected.patch);
    if info["CFBundleShortVersionString"].as_str() != Some(&short) {
        return Err(format!("安装包的版本与发布页 {expected} 不符"));
    }
    let exact = match info.get("DeskKitePreviewVersion") {
        None => Ok(false), // Older Preview bundles only declare the numeric version.
        Some(value) if value.as_str().and_then(|s| Version::parse(s).ok()).as_ref() == Some(expected) => Ok(true),
        Some(_) => Err(format!("安装包的完整版本号与发布页 {expected} 不符")),
    }?;
    payload::inspect(candidate, info["CFBundleExecutable"].as_str().ok_or("安装包缺少主程序名称")?)?;
    Ok(exact)
}

fn assess(candidate: &Path, current: Option<&Path>) -> Result<&'static str, String> {
    let kind = fs::symlink_metadata(candidate).map_err(|_| "安装包中缺少 DeskKite")?;
    if !kind.is_dir() || !verify(candidate, r#"identifier "dev.deskkite.preview""#)? {
        return Err("安装包中的 DeskKite 应用签名校验失败".into());
    }
    let Some(current) = current else { return Ok(UNKNOWN) };
    let output = Command::new("/usr/bin/codesign").args(["-d", "-r-"]).arg(current)
        .output().map_err(|_| "无法读取当前应用的签名身份")?;
    if !output.status.success() { return Ok(UNKNOWN); }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let requirement = stdout.lines().chain(stderr.lines()).find_map(|line|
        line.trim_start_matches('#').trim().strip_prefix("designated => ")
    ).filter(|r| !r.is_empty());
    match requirement {
        Some(r) if verify(candidate, r)? => Ok(SAME),
        Some(_) => Ok(CHANGED),
        None => Ok(UNKNOWN),
    }
}

pub(super) fn installer_notice(image: &Path, expected: &Version) -> Result<String, String> {
    let exe = env::current_exe().ok();
    let current = exe.as_deref().and_then(|e| e.ancestors().nth(3))
        .filter(|a| a.extension().is_some_and(|ext| ext == "app"));
    let installed = Path::new("/Applications").join(APP);
    let current = current.or_else(|| installed.is_dir().then_some(installed.as_path()));
    let mount = tempfile::Builder::new().prefix("deskkite-preview-").tempdir()
        .map_err(|_| "无法创建更新检查目录")?;
    let attach = Command::new("/usr/bin/hdiutil").args(["attach", "-readonly", "-nobrowse",
        "-noautoopen", "-mountpoint"]).arg(mount.path()).arg(image)
        .stdin(Stdio::null()).output().map_err(|_| "无法运行系统磁盘映像检查")?;
    if !attach.status.success() { return Err("无法只读打开更新磁盘映像".into()); }
    // Unmount before deleting the directory. Never recursively clean a mounted volume.
    let mount = mount.keep();
    // Previously published disk images use the original 2.x bundle name.
    // A broken or untrusted new bundle must still fail validation.
    let app = match fs::symlink_metadata(mount.join(APP)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => mount.join("DeskKite 2 Preview.app"),
        _ => mount.join(APP),
    };
    let result = assess(&app, current).and_then(|notice| {
        if declared_version(&app, expected)? {
            Ok(format!("版本 {expected} 已核对。{notice}"))
        } else {
            Ok(format!("此安装包只记录了主版本，无法核对 {expected} 的构建序号。{notice}"))
        }
    });
    let detached = Command::new("/usr/bin/hdiutil").arg("detach").arg(&mount)
        .stdin(Stdio::null()).output();
    if !detached.is_ok_and(|o| o.status.success()) {
        return Err("更新检查磁盘未能推出，请在访达中推出后重试".into());
    }
    fs::remove_dir(&mount).map_err(|_| "无法清理更新检查目录")?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed_fixture(root: &Path, identifier: &str, build: &str) {
        let contents = root.join("Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::write(contents.join("Info.plist"), format!(r#"<plist version="1.0"><dict>
            <key>CFBundleExecutable</key><string>Fixture</string>
            <key>CFBundleIdentifier</key><string>{identifier}</string>
            <key>CFBundleVersion</key><string>{build}</string>
            <key>CFBundleShortVersionString</key><string>2.0.0</string>
            <key>CFBundlePackageType</key><string>APPL</string>
            </dict></plist>"#)).unwrap();
        fs::copy("/usr/bin/true", contents.join("MacOS/Fixture")).unwrap();
        let engine = contents.join("MacOS/libdk_engine.dylib");
        let mut clang = Command::new("/usr/bin/clang").args(["-dynamiclib", "-x", "c", "-","-o"])
            .arg(&engine).stdin(Stdio::piped()).spawn().unwrap();
        use std::io::Write;
        clang.stdin.take().unwrap().write_all(b"void dk_read(void){} void dk_send(void){} void dk_pixels(void){}").unwrap();
        assert!(clang.wait().unwrap().success());
        assert!(Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(&engine).status().unwrap().success());
        assert!(Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"])
            .arg(root).output().unwrap().status.success());
    }

    #[test]
    fn checks_release_version_in_bundle_metadata() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("Preview.app");
        signed_fixture(&app, "dev.deskkite.preview", "20001");
        let expected = Version::parse("2.0.0-beta.12").unwrap();
        assert!(!declared_version(&app, &expected).unwrap());
        assert!(declared_version(&app, &Version::parse("2.1.0-beta.12").unwrap()).is_err());
        let plist = app.join("Contents/Info.plist");
        let original = fs::read_to_string(&plist).unwrap();
        for tag in ["<string>2.0.0-beta.12</string>", "<string>2.0.0-alpha.12</string>", "<integer>12</integer>"] {
            fs::write(&plist, original.replace("</dict>", &format!("<key>DeskKitePreviewVersion</key>{tag}</dict>"))).unwrap();
            if tag.contains("beta.12") { assert!(declared_version(&app, &expected).unwrap()); }
            else { assert!(declared_version(&app, &expected).is_err()); }
        }
    }

    #[test]
    fn updater_checks_engine_structure_and_host_slice_without_executing_it() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join(APP);
        signed_fixture(&app, "dev.deskkite.preview", "1");
        let bin = app.join("Contents/MacOS");
        let engine = bin.join("libdk_engine.dylib");
        let check = || payload::inspect(&app, "Fixture");
        assert!(check().is_ok());
        fs::remove_file(&engine).unwrap();
        assert!(check().unwrap_err().contains("远控引擎"));
        std::os::unix::fs::symlink("/usr/bin/true", &engine).unwrap();
        assert!(check().is_err());
        fs::remove_file(&engine).unwrap();
        fs::copy("/usr/bin/true", &engine).unwrap();
        assert!(check().is_err());
        const VALID: &str = "void dk_read(void){} void dk_send(void){} void dk_pixels(void){}";
        let source = tmp.path().join("engine.c");
        for (arches, symbols, ok) in [
            (vec![std::env::consts::ARCH], "void dk_send(void){}", false),
            (vec![if cfg!(target_arch="aarch64") {"x86_64"} else {"arm64"}], VALID, false),
            (vec!["arm64", "x86_64"], VALID, true),
        ] {
            fs::write(&source, format!("__attribute__((constructor)) void never_run(void){{__builtin_trap();}} {symbols}")).unwrap();
            let mut cc = Command::new("/usr/bin/clang");
            for arch in arches {
                cc.args(["-arch", if arch == "aarch64" {"arm64"} else {arch}]);
            }
            assert!(cc.arg("-dynamiclib").arg(&source).arg("-o").arg(&engine).status().unwrap().success());
            assert_eq!(check().is_ok(), ok);
        }
        assert!(payload::inspect(&app, "../MacOS/Fixture").is_err());
    }

    #[test]
    fn checks_actual_application_signatures() {
        let tmp = tempfile::tempdir().unwrap();
        let current = tmp.path().join("Current.app");
        let candidate = tmp.path().join("Candidate.app");
        signed_fixture(&current, "dev.deskkite.preview", "1");
        assert_eq!(assess(&current, Some(&current)).unwrap(), SAME);
        assert_eq!(assess(&current, None).unwrap(), UNKNOWN);
        signed_fixture(&candidate, "dev.deskkite.preview", "2");
        assert_eq!(assess(&candidate, Some(&current)).unwrap(), CHANGED);
        fs::write(candidate.join("Contents/Info.plist"), "<plist/>").unwrap();
        assert!(assess(&candidate, Some(&current)).is_err());
        let other = tmp.path().join("Other.app");
        signed_fixture(&other, "dev.deskkite.other", "2");
        assert!(assess(&other, Some(&current)).is_err());
    }
}
