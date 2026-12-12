//! Stable release discovery and desktop installer downloads. This client never sends directory credentials to GitHub.
use reqwest::blocking::Client;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    time::{Duration, Instant},
};

#[cfg(not(target_os = "android"))]
mod desktop;
#[cfg(not(target_os = "android"))]
pub use desktop::{DesktopInstaller, DownloadProgress};

#[cfg(target_os = "macos")]
mod mac_installer;
#[cfg(windows)]
mod windows_installer;


const REPO: &str = "syczk301/DeskKite";
const PAGE: usize = 25;
const MAX_BYTES: u64 = 2 * 1024 * 1024;
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    browser_download_url: String,
    #[cfg(not(target_os = "android"))]
    digest: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PreviewUpdate {
    pub message: String,
    pub release_url: Option<String>,
    #[cfg(not(target_os = "android"))]
    #[serde(skip)]
    pub installer: Option<DesktopInstaller>,
}

fn stable_version(tag: &str) -> Option<Version> {
    let version = Version::parse(tag.strip_prefix("v")?).ok()?;
    (version.major == 2 && version.pre.is_empty() && version.build.is_empty()).then_some(version)
}

fn select(
    current: &Version,
    installer: &str,
    releases: impl Iterator<Item = Release>,
) -> PreviewUpdate {
    let mut latest = None;
    let mut latest_compatible = None;
    #[cfg(not(target_os = "android"))]
    let mut payload = None;
    for release in releases.filter(|r| !r.prerelease && !r.draft) {
        let Some(version) = stable_version(&release.tag_name) else {
            continue;
        };
        let expected = format!(
            "https://github.com/{REPO}/releases/download/{}/{installer}",
            release.tag_name
        );
        if let Some(asset) = release.assets.iter().find(|a| {
            a.state == "uploaded"
                && a.size > 0
                && a.name == installer
                && a.browser_download_url == expected
        }) {
            if latest_compatible.as_ref().is_none_or(|v| v < &version) {
                #[cfg(not(target_os = "android"))]
                { payload = DesktopInstaller::from_asset(&version, asset); }
                #[cfg(target_os = "android")]
                let _ = asset;
                latest_compatible = Some(version.clone());
            }
        }
        if latest.as_ref().is_none_or(|v| v < &version) {
            latest = Some(version);
        }
    }
    if let Some(v) = latest_compatible.filter(|v| v > current) {
        return PreviewUpdate {
            #[cfg(not(target_os = "android"))]
            installer: payload,
            message: format!("发现新版本 {v}"),
            release_url: Some(format!(
                "https://github.com/{REPO}/releases/tag/v{v}"
            )),
        };
    }
    let message = match latest {
        None => "更新通道暂无公开版本".to_owned(),
        Some(v) if v > *current => format!("版本 {v} 尚未提供本平台安装包"),
        _ => "当前已是最新版本".to_owned(),
    };
    PreviewUpdate {
        message,
        release_url: None,
        #[cfg(not(target_os = "android"))]
        installer: None,
    }
}

fn platform_installer() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "DeskKite-macOS-arm64.dmg",
        ("windows", "x86_64") => "DeskKite-Windows-x64-setup.exe",
        ("android", "aarch64") => "DeskKite-Android-arm64.apk",
        _ => return None,
    })
}

pub fn check() -> Result<PreviewUpdate, String> {
    let installer = platform_installer().ok_or("更新通道尚未提供当前架构的安装包")?;
    let client = Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("DeskKite/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "无法创建更新连接")?;
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut releases = Vec::new();
    for page in 1..=16 {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or("更新检查超时，请重试")?;
        let response = client
            .get(format!("https://api.github.com/repos/{REPO}/releases"))
            .header("Accept", "application/vnd.github+json")
            .query(&[("per_page", PAGE), ("page", page)])
            .timeout(remaining)
            .send()
            .map_err(|_| "无法连接 GitHub，请检查网络后重试")?;
        match response.status().as_u16() {
            200 => (),
            403 | 429 => return Err("GitHub 暂时限制了更新查询，请稍后重试".into()),
            _ => return Err("版本列表暂时不可用，请稍后重试".into()),
        }
        let mut bytes = Vec::new();
        response
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "下载发行列表失败")?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("发行列表过大，无法完成检查".into());
        }
        let batch: Vec<Release> =
            serde_json::from_slice(&bytes).map_err(|_| "无法读取版本列表")?;
        let last_page = batch.len() < PAGE;
        releases.extend(batch);
        if last_page {
            return Ok(select(
                &Version::parse(CURRENT).map_err(|_| "当前版本号无效")?,
                installer,
                releases.into_iter(),
            ));
        }
    }
    Err("发行列表未完整读取，请稍后重试".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    const APK: &str = "DeskKite-Android-arm64.apk";
    fn release(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: APK.into(),
                state: "uploaded".into(),
                size: 100,
                #[cfg(not(target_os = "android"))]
                digest: Some(format!("sha256:{}", "01".repeat(32))),
                browser_download_url: format!(
                    "https://github.com/{REPO}/releases/download/{tag}/{APK}"
                ),
            }],
        }
    }
    #[test]
    fn stable_channel_is_isolated_and_sorted_by_semver() {
        let mut draft = release("v2.1.2");
        draft.draft = true;
        let mut stable = release("v2.1.3");
        stable.prerelease = true;
        let mut foreign = release("v2.0.15");
        foreign.assets[0].browser_download_url = "https://example.org/file.apk".into();
        let mut empty = release("v2.0.21");
        empty.assets[0].size = 0;
        let mut pending = release("v2.0.22");
        pending.assets[0].state = "new".into();
        let items = vec![
            draft,
            stable,
            foreign,
            empty,
            pending,
            release("v1.5.6-20261208"),
            release("v2.0.10"),
            release("v2.0.2"),
            release("v3.0.0"), release("v2.3.0-beta.1"), release("preview-v2.4.0"),
        ];
        let out = select(
            &Version::parse("2.0.2").unwrap(),
            APK,
            items.into_iter(),
        );
        assert_eq!(
            out.release_url.unwrap(),
            format!("https://github.com/{REPO}/releases/tag/v2.0.10")
        );
    }
    #[test]
    fn current_missing_platform_and_empty_channel_are_distinct() {
        let current = Version::parse("2.0.12").unwrap();
        let check = |asset, items: Vec<Release>| select(&current, asset, items.into_iter()).message;
        assert_eq!(check(APK, vec![release("v1.5.6")]), "更新通道暂无公开版本");
        assert_eq!(
            check(APK, vec![release("v2.0.12")]),
            "当前已是最新版本"
        );
        assert_eq!(
            check(APK, vec![release("v2.0.9")]),
            "当前已是最新版本"
        );
        assert!(check("other", vec![release("v2.0.15")]).contains("本平台安装包"));
    }
}
