use super::{platform_installer, Asset, CURRENT, REPO};
use reqwest::{Client, redirect::Policy, Url};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU8, Ordering},
    time::Duration,
};
use tempfile::NamedTempFile;
use tokio::runtime::{Builder, Runtime};
use tokio_util::sync::CancellationToken;

const MAX_INSTALLER: u64 = 512 * 1024 * 1024;
const BAD_FILE: &str = "安装包完整性校验失败，请重新下载";

#[derive(Clone, Debug)]
pub struct DesktopInstaller {
    name: &'static str,
    version: Version,
    digest: [u8; 32],
    size: u64,
}

#[derive(Default)]
pub struct DownloadProgress {
    percent: AtomicU8,
    cancellation: CancellationToken,
}

impl DownloadProgress {
    pub fn percent(&self) -> u8 { self.percent.load(Ordering::Relaxed) }
    pub fn cancel(&self) { self.cancellation.cancel(); }
    pub fn cancelled(&self) -> bool { self.cancellation.is_cancelled() }
    fn check(&self) -> Result<(), String> {
        if self.cancelled() { Err("已取消下载".into()) } else { Ok(()) }
    }
}

// Keep the file verifier synchronous and bounded. Only waits on the network need
// a wake-up from the UI, including while the server is silent between chunks.
struct DownloadBody<'a> {
    runtime: &'a Runtime,
    progress: &'a DownloadProgress,
    response: reqwest::Response,
    pending: bytes::Bytes,
}

impl Read for DownloadBody<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() { return Ok(0); }
        while self.pending.is_empty() {
            let next = self.runtime.block_on(
                self.progress.cancellation.run_until_cancelled(self.response.chunk())
            );
            self.pending = match next {
                Some(Ok(Some(bytes))) => bytes,
                Some(Ok(None)) => return Ok(0),
                Some(Err(e)) => return Err(std::io::Error::other(e)),
                None => return Err(std::io::ErrorKind::Interrupted.into()),
            };
        }
        bytes::Buf::reader(&mut self.pending).read(buf)
    }
}

fn allowed_asset_host(url: &Url) -> bool {
    url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
        && url.port().is_none() && url.fragment().is_none()
        && matches!(url.host_str(), Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com" | "github-releases.githubusercontent.com"))
}

fn regular(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { return false; }
    }
    !meta.file_type().is_symlink()
}

fn directory(path: &Path) -> Result<(), String> {
    match fs::create_dir(path) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err("无法创建更新缓存目录".into()),
        _ => (),
    }
    let meta = fs::symlink_metadata(path).map_err(|_| "无法读取更新缓存目录")?;
    if meta.is_dir() && regular(&meta) { Ok(()) } else { Err("更新缓存路径无效".into()) }
}

fn mark_download(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut ads = path.as_os_str().to_os_string();
        ads.push(":Zone.Identifier");
        if let Ok(file) = std::fs::File::open(&ads) {
            let mut info = String::new();
            if file.take(4096).read_to_string(&mut info).is_ok()
                && info.lines().any(|line| matches!(line.trim(), "ZoneId=3" | "ZoneId=4")) {
                return Ok(());
            }
        }
        fs::write(ads, b"[ZoneTransfer]\r\nZoneId=3\r\n").map_err(|_| "无法保存 Windows 下载来源标记")?;
    }
    #[cfg(target_os = "macos")]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        // Preserve Launch Services' existing quarantine flags, including a prior user review.
        let existing = std::process::Command::new("/usr/bin/xattr")
            .args(["-p","com.apple.quarantine"]).arg(path).output()
            .map_err(|_| "无法读取 macOS 下载来源标记")?;
        if existing.status.success() && existing.stdout.contains(&b';') { return Ok(()); }
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let result = std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine", &format!("0083;{stamp:x};DeskKite;")])
            .arg(path).output().map_err(|_| "无法记录 macOS 下载来源")?;
        if !result.status.success() { return Err("无法保存 macOS 下载来源标记".into()); }
    }
    Ok(())
}

impl DesktopInstaller {
    #[cfg(target_os = "macos")]
    pub fn installer_notice(&self, image: &Path) -> Result<String, String> {
        super::mac_installer::installer_notice(image, &self.version)
    }

    #[cfg(windows)]
    pub fn installer_notice(&self, file: &Path) -> Result<String, String> {
        super::windows_installer::installer_notice(file, &self.version.to_string())
    }

    pub(super) fn from_asset(version: &Version, asset: &Asset) -> Option<Self> {
        let name = platform_installer()?;
        if asset.name != name || asset.state != "uploaded" || !(1..=MAX_INSTALLER).contains(&asset.size)
            || version <= &Version::parse(CURRENT).ok()?
            || asset.browser_download_url != format!("https://github.com/{REPO}/releases/download/v{version}/{name}") {
            return None;
        }
        let mut digest = [0; 32];
        hex::decode_to_slice(asset.digest.as_deref()?.strip_prefix("sha256:")?, &mut digest).ok()?;
        Some(Self { name, version: version.clone(), digest, size: asset.size })
    }

    fn dir(&self, root: &Path) -> PathBuf {
        root.join("updates").join(format!("{}-{}", self.version, hex::encode(self.digest)))
    }

    // Both a freshly received stream and a cached file must match the original release metadata.
    fn copy_checked(&self, mut source: impl Read, mut out: impl Write, progress: &DownloadProgress) -> Result<(), String> {
        let mut hash = Sha256::new();
        let mut total = 0;
        let mut buf = [0; 65536];
        loop {
            progress.check()?;
            let read = source.read(&mut buf);
            progress.check()?;
            let count = read.map_err(|_| "读取安装包中断，请重试")?;
            if count == 0 { break; }
            total += count as u64;
            if total > self.size { return Err(BAD_FILE.into()); }
            hash.update(&buf[..count]);
            out.write_all(&buf[..count]).map_err(|_| "无法写入安装包，请检查磁盘空间")?;
            progress.percent.store((99 * total / self.size) as u8, Ordering::Relaxed);
        }
        if total != self.size || hash.finalize()[..] != self.digest { return Err(BAD_FILE.into()); }
        progress.check()
    }

    fn checked_path(&self, root: &Path, progress: &DownloadProgress) -> Result<PathBuf, String> {
        let dir = self.dir(root);
        for path in [root.join("updates"), dir.clone()] {
            if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && regular(&m)) {
                return Err("安装包缓存目录无效，请重新下载".into());
            }
        }
        let file = dir.join(self.name);
        let meta = fs::symlink_metadata(&file).map_err(|_| "安装包已移除，请重新下载")?;
        if !meta.is_file() || !regular(&meta) || meta.len() != self.size { return Err(BAD_FILE.into()); }
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1).custom_flags(0x00200000); // FILE_SHARE_READ, OPEN_REPARSE_POINT
        }
        let handle = options.open(&file).map_err(|_| "无法读取已下载的安装包")?;
        self.copy_checked(handle, std::io::sink(), progress)?;
        Ok(file)
    }

    fn stage(&self, root: &Path, source: impl Read, progress: &DownloadProgress) -> Result<PathBuf, String> {
        directory(&root.join("updates"))?;
        let dir = self.dir(root);
        directory(&dir)?;
        let mut part = NamedTempFile::new_in(&dir).map_err(|_| "无法创建临时下载文件")?;
        self.copy_checked(source, &mut part, progress)?;
        part.as_file().sync_all().map_err(|_| "无法保存安装包")?;
        mark_download(part.path())?;
        progress.check()?;
        let ready = dir.join(self.name);
        part.persist(&ready).map_err(|_| "无法保存校验完成的安装包")?;
        progress.percent.store(100, Ordering::Relaxed);
        Ok(ready)
    }

    pub fn prepare_open(&self, root: &Path, progress: &DownloadProgress) -> Result<PathBuf, String> {
        let path = self.checked_path(root, progress)?;
        mark_download(&path)?;
        progress.check()?;
        Ok(path)
    }

    pub fn download(&self, root: &Path, progress: &DownloadProgress) -> Result<PathBuf, String> {
        progress.check()?;
        if let Ok(file) = self.checked_path(root, progress) {
            mark_download(&file)?;
            progress.check()?;
            progress.percent.store(100, Ordering::Relaxed);
            return Ok(file);
        }
        progress.check()?;
        let client = Client::builder().https_only(true)
            .connect_timeout(Duration::from_secs(12)).timeout(Duration::from_secs(300))
            .user_agent(concat!("DeskKite/", env!("CARGO_PKG_VERSION")))
            .redirect(Policy::custom(|a| {
                if a.previous().len() <= 3 && allowed_asset_host(a.url()) { a.follow() }
                else { a.error("untrusted release asset redirect") }
            })).build().map_err(|_| "无法创建更新连接")?;
        let url = format!("https://github.com/{REPO}/releases/download/v{}/{}", self.version, self.name);
        self.transfer(root, progress, client.get(url))
    }

    fn transfer(&self, root: &Path, progress: &DownloadProgress, request: reqwest::RequestBuilder) -> Result<PathBuf, String> {
        // This runs on the desktop background worker. Drop all network tasks on
        // return without waiting for a blocking system DNS lookup to finish.
        let runtime = Builder::new_current_thread().enable_all().build().map_err(|_| "无法创建更新连接")?;
        let result = self.receive(root, progress, &runtime, request);
        runtime.shutdown_background();
        result
    }

    fn receive(&self, root: &Path, progress: &DownloadProgress, runtime: &Runtime, request: reqwest::RequestBuilder) -> Result<PathBuf, String> {
        let response = runtime.block_on(progress.cancellation.run_until_cancelled(async { request.send().await }))
            .ok_or("已取消下载")?.map_err(|_| "下载连接失败，请重试")?;
        progress.check()?;
        if response.status().as_u16() != 200 { return Err("发行文件暂不可用，请重新检查更新".into()); }
        if response.content_length().is_some_and(|n| n != self.size) { return Err(BAD_FILE.into()); }
        self.stage(root, DownloadBody { runtime, progress, response, pending: bytes::Bytes::new() }, progress)
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests {
    use super::*;

    const BYTES: &[u8] = b"preview installer test fixture";

    fn release() -> (Version, Asset) {
        let version = Version::parse("2.0.42").unwrap();
        let name = platform_installer().unwrap();
        let asset = Asset {
            name: name.into(), state: "uploaded".into(), size: BYTES.len() as u64,
            browser_download_url: format!("https://github.com/{REPO}/releases/download/v{version}/{name}"),
            digest: Some(format!("sha256:{:x}", Sha256::digest(BYTES))),
        };
        (version, asset)
    }

    fn stalled_download(partial_body: bool) {
        use std::{net::TcpListener, sync::Arc, thread, time::Instant};
        let (v, asset) = release();
        let plan = DesktopInstaller::from_asset(&v, &asset).unwrap();
        let home = tempfile::tempdir().unwrap();
        let progress = Arc::new(DownloadProgress::default());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/installer", listener.local_addr().unwrap());
        let signal = progress.clone();
        let peer = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
                assert!(request.len() < 8192);
            }
            if partial_body {
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\np", BYTES.len()).unwrap();
                let start = Instant::now();
                while signal.percent() == 0 {
                    assert!(start.elapsed() < Duration::from_secs(3));
                    thread::sleep(Duration::from_millis(5));
                }
            }
            thread::sleep(Duration::from_millis(50));
            let cancelled = Instant::now();
            signal.cancel();
            match socket.read(&mut [0]) {
                Ok(0) => (),
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => (),
                other => panic!("expected cancellation to close the connection: {other:?}"),
            }
            cancelled
        });
        let request = reqwest::ClientBuilder::new().no_proxy().timeout(Duration::from_secs(6))
            .build().unwrap().get(url);
        let result = plan.transfer(home.path(), &progress, request);
        let cancelled = peer.join().unwrap();
        assert!(cancelled.elapsed() < Duration::from_secs(2));
        assert_eq!(result.unwrap_err(), "已取消下载");
        assert_eq!(progress.percent() > 0, partial_body);
        let dir = plan.dir(home.path());
        if partial_body { assert_eq!(fs::read_dir(dir).unwrap().count(), 0); }
        else { assert!(!dir.exists()); }
    }

    #[test]
    fn cancellation_interrupts_pending_headers() { stalled_download(false); }

    #[test]
    fn cancellation_interrupts_stalled_body_and_removes_partial_file() { stalled_download(true); }

    #[test]
    fn only_valid_newer_platform_assets_are_downloadable() {
        let (v, mut asset) = release();
        assert!(DesktopInstaller::from_asset(&v, &asset).is_some());
        assert!(DesktopInstaller::from_asset(&Version::parse(CURRENT).unwrap(), &asset).is_none());
        for value in [None, Some("sha256:0123".into()), Some(format!("md5:{}", "0".repeat(64)))] {
            asset.digest = value;
            assert!(DesktopInstaller::from_asset(&v, &asset).is_none());
        }
        let (_, mut asset) = release();
        asset.size = MAX_INSTALLER + 1;
        assert!(DesktopInstaller::from_asset(&v, &asset).is_none());
        let (_, mut asset) = release();
        asset.browser_download_url.push_str("?other");
        assert!(DesktopInstaller::from_asset(&v, &asset).is_none());
    }

    #[test]
    fn redirects_require_an_exact_https_asset_host() {
        for url in [
            "http://release-assets.githubusercontent.com/file",
            "https://release-assets.githubusercontent.com.example.org/file",
            "https://objects.githubusercontent.com:444/file",
            "https://user@objects.githubusercontent.com/file",
            "https://github.com/another/repo",
        ] {
            assert!(!allowed_asset_host(&Url::parse(url).unwrap()));
        }
        assert!(allowed_asset_host(&Url::parse("https://release-assets.githubusercontent.com/file?sig=example").unwrap()));
    }

    #[test]
    fn failed_or_cancelled_downloads_never_replace_a_valid_installer() {
        let (v, asset) = release();
        let plan = DesktopInstaller::from_asset(&v, &asset).unwrap();
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let progress = DownloadProgress::default();
        let path = plan.stage(root, BYTES, &progress).unwrap();
        assert_eq!(progress.percent(), 100);
        assert_eq!(path, plan.prepare_open(root, &progress).unwrap());
        #[cfg(target_os = "macos")]
        assert!(std::process::Command::new("/usr/bin/xattr").args(["-p","com.apple.quarantine"]).arg(&path)
            .output().unwrap().stdout.starts_with(b"0083;"));
        #[cfg(windows)]
        assert!(fs::read_to_string(format!("{}:Zone.Identifier",path.display())).unwrap().contains("ZoneId=3"));
        for bytes in [vec![0; BYTES.len()], BYTES[1..].to_vec(), BYTES.repeat(2)] {
            assert!(plan.stage(root, bytes.as_slice(), &progress).is_err());
            assert_eq!(fs::read(&path).unwrap(), BYTES);
        }
        let cancelled = DownloadProgress::default();
        cancelled.cancel();
        assert!(plan.stage(root, BYTES, &cancelled).is_err());
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::write(&path, vec![0; BYTES.len()]).unwrap();
        assert!(plan.prepare_open(root, &progress).is_err());
        plan.stage(root, BYTES, &progress).unwrap();
        assert_eq!(fs::read(&path).unwrap(), BYTES);
    }

    #[test]
    fn reopening_keeps_the_systems_existing_origin_record() {
        let (v, a) = release();
        let plan = DesktopInstaller::from_asset(&v, &a).unwrap();
        let root = tempfile::tempdir().unwrap();
        let progress = DownloadProgress::default();
        let file = plan.stage(root.path(), BYTES, &progress).unwrap();
        #[cfg(target_os = "macos")] {
            let previous = "00c3;abcdef12;DeskKite 2 Preview;test";
            let xattr = "/usr/bin/xattr";
            assert!(std::process::Command::new(xattr).args(["-w", "com.apple.quarantine", previous])
                .arg(&file).status().unwrap().success());
            plan.prepare_open(root.path(), &progress).unwrap();
            let read = std::process::Command::new(xattr).args(["-p","com.apple.quarantine"])
                .arg(&file).output().unwrap();
            assert_eq!(String::from_utf8(read.stdout).unwrap().trim(), previous);
        }
        #[cfg(windows)] {
            let ads = format!("{}:Zone.Identifier", file.display());
            let previous = "[ZoneTransfer]\r\nZoneId=4\r\n";
            fs::write(&ads, previous).unwrap();
            plan.prepare_open(root.path(), &progress).unwrap();
            assert_eq!(fs::read_to_string(ads).unwrap(), previous);
        }
    }

    #[cfg(unix)]
    #[test]
    fn linked_cache_directory_is_rejected() {
        let (v, a) = release();
        let plan = DesktopInstaller::from_asset(&v, &a).unwrap();
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("updates")).unwrap();
        assert!(plan.stage(root.path(), BYTES, &DownloadProgress::default()).is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(),0);
    }
}
