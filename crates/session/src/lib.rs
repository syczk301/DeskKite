pub mod terminal;
pub mod transfer;
/// Inverse of AspectFit. Letterbox margins must never send clicks.
pub fn coords(x: f32, y: f32, w: f32, h: f32, fw: u32, fh: u32) -> Option<(i32, i32)> {
    if fw == 0 || fh == 0 || w <= 0. || h <= 0. {
        return None;
    }
    let k = (w / fw as f32).min(h / fh as f32);
    let a = (x - (w - fw as f32 * k) / 2.) / k;
    let b = (y - (h - fh as f32 * k) / 2.) / k;
    (a >= 0. && b >= 0. && a < fw as f32 && b < fh as f32).then_some((a as i32, b as i32))
}
pub fn allowed(view: bool, op: &str) -> bool {
    matches!(op, "display" | "close" | "password" | "quality" | "fps")
        || (!view && matches!(op, "mouse" | "key" | "text"))
}
#[test]
fn input_policy() {
    for op in ["mouse", "key", "text", "clipboard", "unknown"] {
        assert!(!allowed(true, op))
    }
    assert!(allowed(false, "mouse"));
    assert!(allowed(true, "close"))
}
#[test]
fn letterbox() {
    assert_eq!(
        coords(500., 500., 1000., 1000., 1920, 1080),
        Some((960, 540))
    );
    assert_eq!(coords(100., 10., 1000., 1000., 1920, 1080), None)
}

/// Native custom-quality units are 2% of the resolution-dependent base rate.
pub fn quality(mbps: u32, w: u32, h: u32) -> u32 {
    let px = if w == 0 || h == 0 {
        1920 * 1080
    } else {
        w as u64 * h as u64
    };
    let &(area, rate) = [
        (640 * 480, 400),
        (800 * 600, 500),
        (1024 * 768, 800),
        (1280 * 720, 1000),
        (1366 * 768, 1100),
        (1440 * 900, 1300),
        (1600 * 900, 1500),
        (1920 * 1080, 2073),
        (2048 * 1080, 2200),
        (2560 * 1440, 3000),
        (3440 * 1440, 4000),
        (3840 * 2160, 5000),
        (7680 * 4320, 12000),
    ]
    .iter()
    .min_by_key(|&&(a, _)| px.abs_diff(a))
    .unwrap();
    let base = (rate as f64 * px as f64 / area as f64)
        .round()
        .clamp(1., 120000.);
    (mbps as f64 * 50000. / base).round().clamp(1., 10000.) as u32
}
#[test]
fn rates() {
    assert_eq!(quality(8, 3840, 2160), 80);
    assert_eq!(quality(30, 3840, 2160), 300);
    assert_eq!(quality(15, 0, 0), 362);
}

// FramedStream reports a numeric endpoint when its TCP connection fails.
fn failed_local_endpoint(detail: &str) -> bool {
    use std::net::{IpAddr, SocketAddr};
    let Some(rest) = detail.strip_prefix("failed to connect to ") else { return false };
    let endpoint = rest.split_once(": ").map_or(rest, |(endpoint, _)| endpoint);
    let address = endpoint.parse::<SocketAddr>().map(|socket| socket.ip())
        .or_else(|_| endpoint.parse::<IpAddr>());
    match address {
        Ok(IpAddr::V4(ip)) => ip.is_private() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => ip.is_unique_local() || ip.is_unicast_link_local(),
        Err(_) => false,
    }
}

/// Map only terminal engine events. Never show arbitrary transport text, which
/// may include endpoint addresses, local paths or server-provided content.
pub fn interruption(kind: &str, detail: &str) -> Option<&'static str> {
    if kind.starts_with("restarting") {
        return Some("远端暂时失去响应，请重新连接");
    }
    if kind.starts_with("relay-hint") {
        return Some("直连已中断，请重试");
    }
    if !kind.contains("error") && !kind.contains("close") {
        return None;
    }
    let text = detail.trim().to_ascii_lowercase();
    let timeout = text.contains("deadline has elapsed")
        || text.contains("timed out")
        || text.contains("timeout");
    Some(if text == "encrypted same-account viewing required" {
        "同账号观看验证未通过，请确认两端账号和共享状态后重试"
    } else if text == "this device was not selected for screen sharing" {
        "手机未授权这台设备观看，请在手机上重新选择共享对象"
    } else if text.contains("failed to secure tcp") && timeout {
        "加密握手超时，请检查网络后重试"
    } else if text.contains("remote desktop is offline") || text == "offline" {
        "设备离线，请确认远端已联网并允许接收连接"
    } else if text.contains("failed to connect to rendezvous server") || text.contains("failed to connect via rendezvous server") {
        "无法连接设备注册服务器，请检查网络后重试"
    } else if text.contains("failed to connect to relay server") || text.contains("failed to connect via relay server") {
        "无法连接中继服务器，请检查网络后重试"
    } else if text.contains("reset by the peer") || text.contains("connection reset by peer") {
        "远端连接已断开，请确认设备在线后重试"
    } else if text.contains("connection refused") {
        "连接被拒绝，请确认远端允许接收连接"
    } else if text.contains("key mismatch") {
        "密钥不匹配，请核对两端服务器配置"
    } else if failed_local_endpoint(&text) {
        "无法连接局域网地址，请检查目标设备的服务和防火墙设置"
    } else if text.starts_with("failed to make direct connection to remote desktop") {
        "无法与远端建立直连，请检查两端网络后重试"
    } else if timeout {
        "连接超时，请检查两端网络后重试"
    } else {
        "连接已中断，请检查远端状态后重试"
    })
}

#[test]
fn localized_failures() {
    for (text, expected) in [
        ("Failed to secure tcp: deadline has elapsed: 请稍后再试", "加密握手超时"),
        ("Reset by the peer", "远端连接已断开"),
        ("Remote desktop is offline", "设备离线"),
        ("Failed to connect to relay server: timeout", "无法连接中继服务器"),
        ("Failed to connect to rendezvous server", "无法连接设备注册服务器"),
        ("Failed to connect to 192.168.1.42:21116: Please try later", "无法连接局域网地址"),
        ("Failed to connect to [fd00::2]:21116", "无法连接局域网地址"),
        ("Failed to connect to 192.0.2.10:21116", "连接已中断"),
        ("Failed to connect to 192.168.1.fake:21116", "连接已中断"),
        ("Failed to connect via relay server: Failed to connect to 192.168.1.1:1", "无法连接中继服务器"),
        ("Failed to connect via rendezvous server", "无法连接设备注册服务器"),
        ("Failed to make direct connection to remote desktop", "无法与远端建立直连"),
        ("Connection refused", "连接被拒绝"),
        ("Key mismatch", "密钥不匹配"),
        ("Encrypted same-account viewing required", "同账号观看验证未通过"),
        ("This device was not selected for screen sharing", "手机未授权这台设备观看"),
        ("operation timed out", "连接超时"),
        ("untrusted diagnostic 192.0.2.10:123", "连接已中断"),
    ] {
        let msg = interruption("custom-error", text).unwrap();
        assert!(msg.starts_with(expected));
        assert!(!msg.contains("192.0.2.10"));
    }
    assert_eq!(interruption("input-password", "timeout"), None);
    assert_eq!(interruption("relay-hint2", "timeout"), Some("直连已中断，请重试"));
}
