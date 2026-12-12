//! Line icons embedded in the desktop client. No network or runtime assets.
use gpui::{prelude::*, *};
use std::borrow::Cow;

pub(super) struct Symbols;

pub(super) fn icon(name: &'static str, size: f32, tint: u32) -> Svg {
    svg().path(name).size(px(size)).flex_none().text_color(rgb(tint))
}

impl AssetSource for Symbols {
    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let stroke = match path {
            "more-vertical" => r#"<g fill="black" stroke="none"><circle cx="12" cy="5" r="1.95"/><circle cx="12" cy="12" r="1.95"/><circle cx="12" cy="19" r="1.95"/></g>"#,
            "rename" => r#"<path d="M14 3h6m-3 0v18m-3 0h6M13 6H4a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h9m7-12a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2M6 15l2.8-6h.4l2.8 6m-5-2h4"/>"#,
            "trash" => r#"<path d="M3 6h18M9 6V3h6v3m-10 0 1 14a1 1 0 0 0 1 1h10a1 1 0 0 0 1-1l1-14M10 10v7m4-7v7"/>"#,
            "devices" => {
                r#"<rect x="2" y="4" width="15" height="12" rx="2"/><path d="M5 20h7m-3-4v4"/><rect x="15" y="9" width="7" height="12" rx="1.6" fill="white" fill-opacity="0"/>"#
            }
            "grid" => {
                r#"<rect x="3" y="3" width="7" height="7" rx="1.7"/><rect x="14" y="3" width="7" height="7" rx="1.7"/><rect x="3" y="14" width="7" height="7" rx="1.7"/><rect x="14" y="14" width="7" height="7" rx="1.7"/>"#
            }
            "monitor" => {
                r#"<rect x="2.5" y="3.5" width="19" height="13.5" rx="2.5"/><path d="M12 17v3m-4 0h8"/>"#
            }
            "windows" => {
                r#"<path fill="black" stroke="none" d="M2 4l9-1.3V11H2zm10.8-1.5L22 1v10h-9.2zM2 12.8h9v8.4L2 20zm10.8 0H22V23l-9.2-1.5z"/>"#
            }
            "mobile" => r#"<rect x="6" y="2" width="12" height="20" rx="3"/><path d="M11 18.5h2"/>"#,
            "laptop" => {
                r#"<rect x="4" y="4" width="16" height="12" rx="1.7"/><path d="M4 16l-2 3a1 1 0 001 1h18a1 1 0 001-1l-2-3"/>"#
            }
            "swap" => r#"<path d="M3 8h17l-4.5-4.5M21 16H4l4.5 4.5"/>"#,
            "gear" => {
                r#"<circle cx="12" cy="12" r="3.25"/><path d="M9.7 3.1l.6-1h3.4l.6 1 .6 1.9 1.8 1 2.3-.5 1.9 3-1.5 1.9v3.2l1.5 1.9-1.9 3-2.3-.5-1.8 1-.6 1.9-.6 1h-3.4l-.6-1-.6-1.9-1.8-1-2.3.5-1.9-3 1.5-1.9v-3.2L3.1 8.5l1.9-3 2.3.5 1.8-1z"/>"#
            }
            "user" => r#"<circle cx="12" cy="8" r="4"/><path d="M4.5 21v-1a7.5 5 0 0115 0v1"/>"#,
            "arrow" => r#"<path d="M4 12h16m-6-6 6 6-6 6"/>"#,
            "right" => r#"<path d="M9 5l7 7-7 7"/>"#,
            "left" => r#"<path d="M15 5l-7 7 7 7"/>"#,
            "minimize" => r#"<path d="M5 12h14"/>"#,
            "close" => r#"<path d="M6 6l12 12m0-12L6 18"/>"#,
            "check" => r#"<path d="M4 12l5 5L20 6"/>"#,
            "refresh" => {
                r#"<path d="M20 4v6h-6M4 20v-6h6m9.8-4.4A8 8 0 005 7.8m-1 6.8a8.1 8.1 0 0015 1.5"/>"#
            }
            "copy" => {
                r#"<rect x="8.2" y="8" width="12.7" height="13.5" rx="2.3"/><path d="M15 5v-.3a2 2 0 00-2-2H5a2 2 0 00-2 2v8A2 2 0 005 15h.2"/>"#
            }
            "cursor" => r#"<path d="M3 3l7 18 3.1-7.5L21 10zM13.5 13.5l6.5 6.5"/>"#,
            "eye" => {
                r#"<path d="M2 12S5.6 5 12 5s10 7 10 7-3.6 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#
            }
            "eye-off" => {
                r#"<path d="M3 3l18 18M5.1 7.7A17 17 0 002 12s3.6 7 10 7c1.5 0 3-.4 4.2-1M10 5.3l2-.3c6.4 0 10 7 10 7l-2.1 3M9.8 10a3 3 0 004.3 4.2"/>"#
            }
            "shield" => r#"<path d="M12 2L4 5v6c0 6 3.5 9 8 11 4.5-2 8-5 8-11V5zM8.5 12l2.4 2.4 4.8-5"/>"#,
            "lock" => {
                r#"<rect x="4" y="10" width="16" height="11" rx="2.5"/><path d="M7 10V7a5 5 0 0110 0v3m-5 4v3"/>"#
            }
            "info" => r#"<circle cx="12" cy="12" r="9.5"/><path d="M12 11v5m0-9v.5"/>"#,
            "key" => r#"<path d="M12 14a6 6 0 11-2-2l9-9h3v4h-3v3h-3z"/><circle cx="7.7" cy="16.5" r=".6"/>"#,
            "keyboard" => {
                r#"<rect x="1.7" y="4.7" width="20.6" height="14.6" rx="2.5"/><path d="M6 9h.1M10 9h.1M14 9h.1M18 9h.1M6 12h.1M10 12h.1M14 12h.1M18 12h.1M8.5 15.4h7"/>"#
            }
            "clipboard" => {
                r#"<path d="M8 5H6a2 2 0 00-2 2v13a2 2 0 002 2h12a2 2 0 002-2V7a2 2 0 00-2-2h-2M8 11h8m-8 5h5"/><rect x="8" y="2" width="8" height="5" rx="1.6"/>"#
            }
            "folder" => {
                r#"<path d="M2 6a2 2 0 012-2h5l2.5 3H20a2 2 0 012 2v9a2 2 0 01-2 2H4a2 2 0 01-2-2zM2 10h20"/>"#
            }
            "terminal" => {
                r#"<rect x="2" y="4" width="20" height="16" rx="3"/><path d="M6 9l3 3-3 3m6 0h5"/>"#
            }
            "tune" => {
                r#"<path d="M3 7h3m6 0h9M3 17h9m6 0h3"/><circle cx="9" cy="7" r="3"/><circle cx="15" cy="17" r="3"/>"#
            }
            "full" => r#"<path d="M3 9V4h5m8 0h5v5m0 6v5h-5m-8 0H3v-5"/>"#,
            "restore" => r#"<path d="M8 4v5H3m18 0h-5V4m0 16v-5h5M3 15h5v5"/>"#,
            "disconnect" => r#"<path d="M12 2v10M6.4 5.7a9 9 0 1011.2 0"/>"#,
            "logout" => r#"<path d="M10 3H5a2 2 0 00-2 2v14a2 2 0 002 2h5m6-14 5 5-5 5M9 12h11"/>"#,
            "signal" => r#"<path d="M4 19v-3m5 3v-7m5 7V8m5 11V4" stroke-width="3"/>"#,
            "sun" => {
                r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.4 1.4m11.2 11.2L19 19m0-14-1.4 1.4M6.4 17.6L5 19"/>"#
            }
            "moon" => r#"<path d="M21 14A9.4 9.4 0 0110 3 9.3 9.3 0 1021 14z"/>"#,
            _ => return Ok(None),
        };
        Ok(Some(Cow::Owned(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{stroke}</svg>"#).into_bytes())))
    }
}

pub(super) fn for_action(label: &str) -> Option<&'static str> {
    Some(match label {
        "设备总览" => "grid",
        "远程协助" => "swap",
        "连接与权限" | "查看权限" => "shield",
        "设置" => "gear",
        "刷新设备" | "正在同步…" | "重新同步" | "重新检查" | "重试" => "refresh",
        "远程控制" => "cursor",
        "观看模式" => "eye",
        "远程终端" => "terminal",
        "发送文件" | "文件" | "传输中" => "folder",
        "剪贴板" => "clipboard",
        "输入" => "keyboard",
        "网络状态" => "signal",
        "控制中心" => "tune",
        "全屏" => "full",
        "退出全屏" => "restore",
        "断开" => "disconnect",
        "退出登录" | "退出登录并关闭 DeskKite" => "logout",
        "返回登录" | "返回设备" | "返回协助" => "left",
        "复制 ID" => "copy",
        "已复制" => "check",
        _ => return None,
    })
}
